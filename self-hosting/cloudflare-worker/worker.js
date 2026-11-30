/**
 * Deploy this Worker on the Cloudflare route:
 *   yourdomain.com/rusty-diving-club/*
 * Change ORIGIN_HOST to the public hostname assigned to your Cloudflare Tunnel,
 * for example club-origin.yourdomain.com.
 *
 * The Worker only handles this route. Other paths continue to GitHub Pages.
 */
const ORIGIN_HOST = 'club-origin.example.com';

export default {
  async fetch(request) {
    const incoming = new URL(request.url);
    const prefix = '/rusty-diving-club';
    if (incoming.pathname !== prefix && !incoming.pathname.startsWith(prefix + '/')) {
      return new Response('Not found', { status: 404 });
    }
    const upstream = new URL(request.url);
    upstream.protocol = 'https:';
    upstream.hostname = ORIGIN_HOST;
    upstream.port = '';
    return fetch(new Request(upstream.toString(), request));
  }
};
