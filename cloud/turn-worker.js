// ScreenPLAY — serviço do relé (Cloudflare Worker).
// Entrega senhas temporárias do relé (TURN da Cloudflare) só para quem está logado no ScreenPLAY:
// o app manda a credencial da conta (ID token do Firebase) e o Worker confere a assinatura do Google.
//
// Como publicar (painel da Cloudflare):
//   1. Workers e Pages → Create application → "Start with Hello World!" (Worker, não Pages) → Deploy.
//   2. Editar código → apague tudo, cole este arquivo inteiro → Implantar.
//   3. Configurações → Variáveis e segredos → adicione dois do tipo "Segredo":
//        TURN_KEY_ID         = o "Turn Token ID" do seu servidor TURN (Realtime → TURN Server)
//        TURN_KEY_API_TOKEN  = o "API Token" desse mesmo servidor TURN
//   A chave fica só aqui na Cloudflare — nunca dentro do app.

const PROJECT = 'screenplay-77fc4';
const JWKS_URL = 'https://www.googleapis.com/service_accounts/v1/jwk/securetoken@system.gserviceaccount.com';
const TTL = 172800;   // 48 h (o máximo que a Cloudflare aceita); o app reaproveita por 24 h

const CORS = {
  'Access-Control-Allow-Origin': '*',
  'Access-Control-Allow-Headers': 'Authorization',
  'Access-Control-Allow-Methods': 'GET, OPTIONS',
};
const json = (body, status, extra = {}) =>
  new Response(JSON.stringify(body), { status, headers: { ...CORS, 'Content-Type': 'application/json', 'Cache-Control': 'no-store', ...extra } });

// ----- conferir a conta (mesma checagem que o ScreenPLAY faz nas salas) -----
let jwks = { at: 0, keys: new Map() };
const b64urlBytes = (s) => {
  const bin = atob(s.replace(/-/g, '+').replace(/_/g, '/') + '==='.slice((s.length + 3) % 4));
  return Uint8Array.from(bin, (c) => c.charCodeAt(0));
};
const b64urlJson = (s) => JSON.parse(new TextDecoder().decode(b64urlBytes(s)));

async function googleKey(kid) {
  if (!jwks.keys.has(kid) || Date.now() - jwks.at > 3600 * 1000) {
    const res = await fetch(JWKS_URL);
    const { keys } = await res.json();
    jwks = { at: Date.now(), keys: new Map(keys.map((k) => [k.kid, k])) };
  }
  const jwk = jwks.keys.get(kid);
  if (!jwk) return null;
  return crypto.subtle.importKey('jwk', jwk, { name: 'RSASSA-PKCS1-v1_5', hash: 'SHA-256' }, false, ['verify']);
}

// Devolve o uid da conta, ou null se a credencial não for válida.
async function accountOf(token) {
  try {
    if (typeof token !== 'string' || token.split('.').length !== 3) return null;
    const [h, p, sig] = token.split('.');
    const header = b64urlJson(h);
    const claims = b64urlJson(p);
    const now = Math.floor(Date.now() / 1000);
    if (header.alg !== 'RS256') return null;
    if (claims.aud !== PROJECT || claims.iss !== `https://securetoken.google.com/${PROJECT}`) return null;
    if (!claims.sub || claims.exp < now - 60 || claims.iat > now + 300) return null;
    const key = await googleKey(header.kid);
    if (!key) return null;
    const ok = await crypto.subtle.verify('RSASSA-PKCS1-v1_5', key, b64urlBytes(sig), new TextEncoder().encode(`${h}.${p}`));
    return ok ? claims.sub : null;
  } catch {
    return null;
  }
}

export default {
  async fetch(request, env) {
    if (request.method === 'OPTIONS') return new Response(null, { status: 204, headers: CORS });
    if (request.method !== 'GET') return json({ error: 'método' }, 405);
    const token = (request.headers.get('Authorization') || '').replace(/^Bearer\s+/i, '');
    const uid = await accountOf(token);
    if (!uid) return json({ error: 'login' }, 401);
    if (!env.TURN_KEY_ID || !env.TURN_KEY_API_TOKEN) return json({ error: 'sem-chave' }, 500);

    const res = await fetch(`https://rtc.live.cloudflare.com/v1/turn/keys/${env.TURN_KEY_ID}/credentials/generate-ice-servers`, {
      method: 'POST',
      headers: { Authorization: `Bearer ${env.TURN_KEY_API_TOKEN}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({ ttl: TTL }),
    });
    if (!res.ok) return json({ error: 'cloudflare', status: res.status }, 502);
    const data = await res.json();
    // A porta 53 costuma ser bloqueada e só faz o app esperar à toa.
    const iceServers = (data.iceServers || [])
      .map((s) => ({ ...s, urls: [].concat(s.urls || []).filter((u) => !/:53(\?|$)/.test(u)) }))
      .filter((s) => s.urls.length);
    return json({ iceServers, ttl: TTL }, 200);
  },
};
