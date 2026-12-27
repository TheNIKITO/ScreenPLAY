//! Ajustes na negociação (SDP), iguais aos da versão em Electron (tuneSdp no renderer.js).
use std::collections::HashSet;

const VIDEO_BITRATES: &str = "x-google-start-bitrate=3000;x-google-min-bitrate=1000;x-google-max-bitrate=25000";

/// Som estéreo com mais qualidade, vídeo começando já com banda alta e, para quem transmite
/// (`prefer`), HEVC antes de H.264 "packetization-mode=1".
pub fn tune(sdp: &str, prefer: bool) -> String {
    let lines: Vec<&str> = sdp.split("\r\n").collect();
    let (mut video, mut h265, mut h264, mut opus) = (HashSet::new(), vec![], vec![], "");
    let mut section = "";
    for l in &lines {
        if let Some(m) = l.strip_prefix("m=") {
            section = m.split(' ').next().unwrap_or("");
        }
        let Some((pt, codec)) = l.strip_prefix("a=rtpmap:").and_then(|r| r.split_once(' ')) else { continue };
        let name = codec.split('/').next().unwrap_or("").to_ascii_uppercase();
        if section == "video" && ["VP8", "VP9", "H264", "H265", "AV1"].contains(&name.as_str()) {
            video.insert(pt);
            let list = if name == "H265" { &mut h265 } else if name == "H264" { &mut h264 } else { continue };
            if !list.contains(&pt) {
                list.push(pt);
            }
        } else if name == "OPUS" && opus.is_empty() {
            opus = pt;
        }
    }
    fn fmtp(l: &str) -> Option<(&str, &str)> {
        l.strip_prefix("a=fmtp:")?.split_once(' ')
    }
    let with_fmtp: HashSet<&str> = lines.iter().filter_map(|l| fmtp(l)).map(|(pt, _)| pt).collect();
    let pm1 = |pt: &str| lines.iter().any(|l| fmtp(l).is_some_and(|(p, f)| p == pt && f.contains("packetization-mode=1")));
    let mut order: Vec<&str> = vec![];
    if prefer {
        order.extend(&h265);
        order.extend(h264.iter().filter(|p| pm1(p)));
        order.extend(h264.iter().filter(|p| !pm1(p)));
    }

    let mut out: Vec<String> = vec![];
    for l in &lines {
        if l.starts_with("m=video") && !order.is_empty() {
            let parts: Vec<&str> = l.split(' ').collect();
            let (head, pts) = parts.split_at(3.min(parts.len()));
            let first = order.iter().filter(|p| pts.contains(p)).copied();
            let rest = pts.iter().filter(|p| !order.contains(p)).copied();
            out.push(head.iter().copied().chain(first).chain(rest).collect::<Vec<_>>().join(" "));
            continue;
        }
        if let Some((pt, f)) = fmtp(l) {
            if pt == opus {
                let extra: Vec<&str> = ["stereo=1", "sprop-stereo=1", "maxaveragebitrate=160000"].into_iter()
                    .filter(|p| !f.split(';').any(|x| x.trim().starts_with(&p[..=p.find('=').unwrap()]))).collect();
                out.push(if extra.is_empty() { l.to_string() } else { format!("{l};{}", extra.join(";")) });
                continue;
            }
            if video.contains(pt) && !f.contains("x-google-") {
                out.push(format!("{l};{VIDEO_BITRATES}"));
                continue;
            }
        }
        out.push(l.to_string());
        if let Some(pt) = l.strip_prefix("a=rtpmap:").and_then(|r| r.split(' ').next()) {
            if video.contains(pt) && !with_fmtp.contains(pt) {
                out.push(format!("a=fmtp:{pt} {VIDEO_BITRATES}"));
            }
        }
    }
    out.join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ordem_e_limites() {
        let sdp = "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111\r\na=rtpmap:111 opus/48000/2\r\na=fmtp:111 minptime=10;useinbandfec=1\r\n\
                   m=video 9 UDP/TLS/RTP/SAVPF 96 97 98 99\r\na=rtpmap:96 VP8/90000\r\na=rtpmap:97 H264/90000\r\na=fmtp:97 packetization-mode=0\r\n\
                   a=rtpmap:98 H264/90000\r\na=fmtp:98 packetization-mode=1\r\na=rtpmap:99 H265/90000\r\n";
        let t = tune(sdp, true);
        assert!(t.contains("m=video 9 UDP/TLS/RTP/SAVPF 99 98 97 96"), "{t}");
        assert!(t.contains("useinbandfec=1;stereo=1;sprop-stereo=1;maxaveragebitrate=160000"));
        assert!(t.contains("a=fmtp:98 packetization-mode=1;x-google-start-bitrate=3000"));
        assert!(t.contains("a=rtpmap:99 H265/90000\r\na=fmtp:99 x-google-start-bitrate=3000"));
        assert!(tune(sdp, false).contains("m=video 9 UDP/TLS/RTP/SAVPF 96 97 98 99"));
        assert_eq!(tune(&t, true), t);
    }
}
