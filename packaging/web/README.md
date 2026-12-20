# Host MailCraft on the web

The web build of MailCraft is a static site with no server-side code, so any static host works.
In the browser, MailCraft connects to JMAP accounts only.

## What's in the zip

Each release has a `mailcraft-web-<version>.zip`. Everything sits in one folder,
`mailcraft-web-<version>/`.

| File | What it is |
|---|---|
| `index.html` | The page |
| `mailcraft-web-<hash>.js` | The wasm-bindgen glue that loads the app |
| `mailcraft-web-<hash>_bg.wasm` | The app itself |
| `_headers` | Sample server settings for Netlify and Cloudflare Pages |
| `.htaccess` | Sample server settings for Apache |
| `fonts/` | The Simplified Chinese font, in release builds; fetched only when needed |
| `HOSTING.md` | This page |
| `README.md`, licences, `ATTRIBUTION.md` | The project's readme, licences and credits |

All URLs in the page are relative (`public_url = "./"` in `apps/mailcraft-web/Trunk.toml`). The
site works from any path, inside an `<iframe>` or from a CDN bucket.

## Put it online

1. Get the zip from the GitHub release, or build it yourself with `packaging/web/package.sh`.
   Building needs `trunk` (`cargo install trunk --locked`) and the `wasm32-unknown-unknown` target.
2. Upload the contents of the `mailcraft-web-<version>/` folder to your static host.
3. Set the [server settings](#server-settings) below. The sample `_headers` and `.htaccess` cover
   the MIME types, caching and compression.
4. Make the JMAP server accept requests from your page. It must send CORS headers for the page's
   origin: `Access-Control-Allow-Origin`, and `Authorization` in `Access-Control-Allow-Headers`.
   Or serve MailCraft from the JMAP server's own domain, which needs no CORS.

## Server settings

| Setting | Value |
|---|---|
| MIME types | `.wasm` as `application/wasm`, `.js` as `text/javascript` |
| Compression | gzip or Brotli for `.wasm`, `.js` and `.html` |
| Caching, hashed files | `Cache-Control: public, max-age=31536000, immutable` |
| Caching, `index.html` | `Cache-Control: no-cache` |
| HTTPS | Required for WebGPU, the clipboard and JMAP passwords |
| CSP | `connect-src` includes the JMAP origin; `script-src` includes `'wasm-unsafe-eval'` |
| Opener isolation | `Cross-Origin-Opener-Policy: same-origin`: a page opened from MailCraft can't reach or navigate its tab. It opens links with `noopener` already; this covers any other way. |
| Sniffing | `X-Content-Type-Options: nosniff` |

Without HTTPS, MailCraft draws with WebGL2 instead of WebGPU.

## What works in the browser

- **Accounts:** JMAP only (RFC 8620 and 8621), over `fetch`. The rest of the window works as on
  the desktop.
- **Passwords** stay in the tab's memory. After a reload, MailCraft asks for them again. A site
  that signs people in itself needs none ([below](#sign-in-through-the-site)).
- **Storage:** mail and accounts are kept in the browser's IndexedDB. If IndexedDB isn't
  available, accounts go to local storage and mail isn't kept. Settings always go to local
  storage.
- **S/MIME `.p12` files** are stored as they came, still encrypted with their password.
  **Unlock…** opens them.
- **Saving and printing** download a file. **Print** downloads a PDF.
- **Backup:** **File › Open & Export › Back up…** downloads everything the browser keeps for the
  site (accounts and their settings, rules, signatures, calendars, contacts; the downloaded
  mail too, when asked) as one `.mailcraft-backup` file, locked with a password if one is
  given. **Restore…** brings such a file in, in this browser or another, in place of what's
  kept there. Nothing goes through a server, and no password is ever in the file. Clearing
  the browser's data for the site removes everything MailCraft keeps: tell your users to make
  a backup first.
- **Desktop only:** IMAP and SMTP, Google and Microsoft sign-in, Exchange, `.pst` files,
  CalDAV and CardDAV, notifications, smart cards, certificate revocation checks, and dragging
  attachments out.

## Sign in through the site

A site that signs people in itself (an identity provider such as Authentik, Keycloak or Entra ID
in front of it, through a reverse proxy) can land whoever signed in in their mailbox: no **Add an
account**, and no password. Put a `mailcraft-profile.json` beside `index.html`. It's an
[organisation's profile](../../docs/organisations.md#the-profile), read as the page starts,
with the site's own account in it:

```json
{
  "organisation": "Example Org",
  "accounts": {
    "site": {
      "jmap": "https://mail.example.org/.well-known/jmap",
      "user": "https://mail.example.org/sso/whoami",
      "auth": "session"
    }
  }
}
```

- `user` answers who signed in, as JSON: `{"email": "ana@example.org", "name": "Ana Lima"}`.
  Without it, the JMAP session's `username` says.
- `"auth": "session"`: requests to the JMAP server carry the site's cookies and no
  `Authorization` header, so the proxy knows the user by their sign-in and adds what the mail
  server needs. The cookies go only to the page's origin and to those of the profile's
  addresses. Another origin needs CORS with credentials: `Access-Control-Allow-Origin` set to
  the page's origin (never `*`) and `Access-Control-Allow-Credentials: true`.
- `"auth": "bearer"` with `"token": "https://sso.example.org/mailcraft-token"`: that address
  answers an access token (`{"access_token": "…", "expires_in": 300}`), asked with the site's
  cookies. It's sent as `Authorization: Bearer`, and asked again when the server refuses it.
- The cookies go with the requests, so the proxy has to guard against requests from other
  sites: `SameSite=Lax` or `Strict` cookies, and an `Origin` check on the JMAP server's
  addresses.
- The account is added on the first visit and found again on later ones. When the sign-in
  ends, the account says so; reloading the page signs in again through the site.
- A site account is whoever the site signed in's. When someone else signs in on the same
  browser, the account the site added for the one before is removed, with everything it kept
  in the browser. An account added by hand stays, on the site's own JMAP server too (a team's
  mailbox, say). The browser keeps which accounts the site added in `site-accounts.json`.
- `requireEncryption` holds as on the desktop: the profile's addresses are `https`, but
  `localhost`.

Two URL flags help with testing:

- `?sample` opens the sample mailbox. Nothing is kept.
- `?webgl` forces WebGL2 even where WebGPU is available.

## Test it locally

In the unzipped folder, run:

```sh
python3 -m http.server 8774
```

Then open http://localhost:8774/?sample.
