# MailCraft in an organisation

An IT department can give everyone the same MailCraft: its look, the settings it wants, the
servers of its mail domains, a signature and a notice under every message, templates to put into
messages, and its policies.
Each setting is a **default** (people may change it) or **locked** (they can't). This is the
**organisation profile**, read as MailCraft starts. Without one, MailCraft is as it always is.

People see what it sets in **File › Info** (where it came from, what it locks, its rules, and
what of it couldn't be taken), locked settings greyed out with **Set by your organisation**, and
the organisation's name and logo in **File › About**, beside MailCraft's own. Through
`mailcraft-cli` or an AI agent, a locked setting's command still says what it is; a change is
refused.

## Where MailCraft reads it

In this order, a later one over an earlier one:

1. `policies.json` beside a portable copy (the folder `MailCraftData` is in): defaults only, since
   the person carrying it can change it. What it locks is a default there, and what is nothing but
   a rule isn't taken: `disclaimer`, `requireEncryption`, `certificateExceptions`,
   `accounts.onlyOrganisationDomains` and `accounts.lookups`; nor its signatures, where the
   computer's own profile locks one. File › Info says which were left out.
2. `policies.json` only an administrator can write:

   | System | Place | Taken when |
   |---|---|---|
   | Windows | `%ProgramData%\MailCraft\policies.json` | Administrators, SYSTEM or TrustedInstaller own it and its folder, and no one else may change, replace or delete it. Every user may make files in `%ProgramData%`, so one they made is refused. |
   | macOS | `/Library/Application Support/MailCraft/policies.json` | root owns it and its folder, and neither is writable by anyone else (`sudo chown root:wheel`, mode 644). |
   | Linux, the BSDs | `/etc/mailcraft/policies.json` (FreeBSD: `/usr/local/etc/mailcraft/` too) | As on macOS. |

   A **Flatpak** sees the computer's `/etc` only once its administrator allows it, once:
   `flatpak override --system --filesystem=host-etc:ro io.github.zidan44.MailCraft`. Inside
   it, root and every other user show as one, so keep `/etc/mailcraft` root's alone.

   On Linux and the BSDs, `users/<login name>.json` beside it (`/etc/mailcraft/users/zoe.json`,
   root's alone too) is that person's own, over the computer's: their account's address, or their
   details for the signature.

   On Windows, the file's owner is read through PowerShell: where PowerShell is held to its
   constrained language (AppLocker, WDAC), the file can't be checked and is refused, so use
   Group Policy there.
3. **Windows:** Group Policy and Intune, `Software\Policies\MailCraft`, the user's then the
   computer's. `packaging/windows/policy/` has MailCraft's ADMX template and its English
   strings: copy `MailCraft.admx` into `PolicyDefinitions` and `en-US\MailCraft.adml` into its
   `en-US` (or the domain's Central Store). **macOS:** a configuration profile for
   `io.github.zidan44.MailCraft`, installed by an MDM (`packaging/macos/MailCraft.mobileconfig`
   is a sample), the user's then the computer's.

A policy in the user's own `Software\Policies` (HKCU) holds against everyone who can't change
their own registry; on a computer where they can, locks are best set for the computer (HKLM).

**In the browser,** the web app reads `mailcraft-profile.json` beside its `index.html` as it
starts, asked with the site's cookies (a site may make one for each person). Whoever hosts the
page sets it, so its locks hold there. Its errors go to the browser's console, and its logo is
an address on the site. It can also give the site's own account (`accounts.site`, below):
whoever signed in to the site lands in their mailbox, with nothing to type
([Host MailCraft on the web](../packaging/web/README.md#sign-in-through-the-site)).

## The profile

JSON. Every part is optional; what can't be read is said in File › Info and left out, never a
reason to refuse the rest.

```json
{
  "organisation": "Contoso",
  "logo": "C:\\ProgramData\\MailCraft\\contoso.png",
  "contact": "IT help desk, extension 4000",
  "theme": {"value": "system", "locked": false},
  "language": "de",
  "updates": {"value": "off", "locked": true},
  "settings": {
    "accent": "#0f6cbd",
    "plainTopBar": {"value": true, "locked": true},
    "autoPictures": {"value": false, "locked": true},
    "answeredInvites": "delete",
    "agentsRun": {"value": false, "locked": true}
  },
  "requireEncryption": true,
  "certificateExceptions": false,
  "accounts": {
    "onlyOrganisationDomains": true,
    "domains": ["contoso.example"],
    "servers": {
      "contoso.example": {
        "imap": "mail.contoso.example:993:tls",
        "smtp": "mail.contoso.example:587:starttls",
        "caldav": "https://mail.contoso.example/SOGo/dav/",
        "carddav": "https://mail.contoso.example/SOGo/dav/"
      }
    },
    "autoconfig": "https://config.contoso.example/mail/config-v1.1.xml",
    "lookups": {"thunderbird": false, "mx": false, "dns": true, "domain": true},
    "microsoft": {"clientId": "00000000-0000-0000-0000-000000000000", "tenant": "contoso.example"},
    "preset": {"address": "{user}@contoso.example", "name": "{fullName}"}
  },
  "signature": {
    "name": "Contoso",
    "text": "{name}\n{title}, {department}\nPhone {phone}",
    "html": "<p><b>{name}</b><br>{title}, {department}</p>",
    "locked": true,
    "newMessages": true,
    "replies": true
  },
  "signatures": [
    {"accounts": ["support@contoso.example", "*-team@contoso.example"], "name": "Contoso", "text": "The Contoso team", "locked": true}
  ],
  "directories": [
    {"name": "Contoso staff", "server": "ldap.contoso.example:636", "base": "ou=people,dc=contoso,dc=example",
     "user": "uid={user},ou=people,dc=contoso,dc=example"}
  ],
  "disclaimer": {"text": "This message may be confidential.", "html": "<p><small>This message may be confidential.</small></p>"},
  "templates": [
    {"title": "Directions", "text": "Reception is on the ground floor, by the main entrance."},
    {"title": "Data protection", "html": "<p>How we keep your data: <a href=\"https://contoso.example/privacy\">contoso.example/privacy</a></p>"}
  ],
  "profiles": [
    {"domains": ["fabrikam.example"], "organisation": "Fabrikam", "signature": {"text": "{name}, Fabrikam"}}
  ]
}
```

| Key | What it sets |
|---|---|
| `organisation`, `logo`, `contact` | The name and logo (PNG, JPEG, GIF, WebP or BMP, 2 MB at most) in File › About, and who to ask in File › Info. |
| `theme` | `light`, `dark` or `system`. |
| `language` | The interface language's code (`de`, `pt-br`…), or `auto`. |
| `updates` | `on` (as the copy was installed), `stable` (releases only) or `off`. Locked off, File › About doesn't check either. |
| `settings` | Any of MailCraft's settings, by its key in `ui.json`'s `prefs` (`accent`, `plainTopBar`, `compact`, `readingPane`, `autoPictures`, `answeredInvites`, `undoSendSecs`, `agents`, `agentsRun`…): its value, a default, or `{"value": …, "locked": true}`. What a person keeps for themselves (folders open, panes folded, searches lately) isn't set. |
| `requireEncryption` | `true`: no connection without encryption (IMAP, POP, SMTP, Exchange, JMAP, calendars and contacts, LDAP directories). An account that has one is held back and says why, and such a directory isn't asked; none can be set up or changed to one. |
| `certificateExceptions` | `false`: no certificate trusted by hand (by its fingerprint, or from a file), and those trusted so before aren't used. An organisation's own authority goes into the computer's trust store, which MailCraft uses. |
| `accounts.servers` | Each mail domain's servers: `imap`, `pop`, `smtp` (`host:port:tls|starttls|none`, or `{"host", "port", "security"}`; port and security may be left out: security then follows the port, STARTTLS on 587, 143, 110 and 389, TLS on any other), `caldav`, `carddav`, `ews`, `jmap` (https addresses), `graph` (`true`: Exchange Online through Microsoft Graph). An address of the domain and a password are then all an account needs. Server rules (ManageSieve) are on the mail server itself, as always. |
| `accounts.onlyOrganisationDomains` | `true`: accounts of the organisation's domains only (`accounts.domains`, the profiles' `domains`, and those `servers` names). |
| `accounts.autoconfig` | An autoconfig file asked before anything else, for any address. Its `<documentation url="…">` pages (a `<descr lang="…">` each, in as many languages as you like) are offered in File › Info, as a domain's own autoconfig file's are: where to change a password, say. |
| `accounts.lookups` | Each way an address's servers are looked for, on unless `false`: `domain` (its own autoconfig files), `thunderbird` (Thunderbird's provider database; also what finds a mail service's own servers for a certificate made out to its names, issue #402), `mx` (its mail exchanger's provider), `dns` (service records). |
| `accounts.site` | In the browser only, in the profile for everyone: the account of whoever signed in to the site serving the page. `jmap`, its JMAP session's address; `user`, an address answering who signed in (`{"email", "name"}`; without it, the JMAP session's user name); `auth`: `session` (the default: the site's own sign-in, its cookies, goes with each request to the page's origin and those of these addresses, and no password), or `bearer` with `token`, an address answering an access token (`{"access_token"}`, asked with the site's cookies, and again when it's refused). The account is added once, and signed in to so at each visit. |
| `accounts.microsoft` | The organisation's own Microsoft 365 app registration: `clientId`, and `tenant` (its directory's id or domain; without it, any work or school account). It's for the accounts of the organisation's domains (a domain's profile's for its own; the others: `accounts.domains`, those it names servers for, and `tenant` when it's a domain); any other account, a personal one among them, signs in as it always did. An account of those domains signed in before signs in once more. Registering it, and granting its permissions for everyone: [An organisation's own app](oauth.md#an-organisations-own-app). |
| `accounts.preset` | Each person's own account, in the profile for everyone: MailCraft starts with it filled in and asks for its password only (or for the sign-in in the browser, where its servers take one). `address`: `{user}` in it is the login name on this computer; where addresses aren't made from it, give each person's as `AccountAddress` below, or in their own file on Linux. `name`: `{fullName}` is the person's name as the system has it; without one, they type it. It's offered once, and not where an account of its domain is there; closed, **Add account** still opens with it. `locked`: the account can't be removed, nor its address changed. Not in the browser, where `accounts.site` does it. |
| `directories` | LDAP directories to look people up in, beside the person's own (at most 20). Each has `server` (as in `accounts.servers`; `tls` on port 636 unless said), and may have `name`, `base` (where in it people are), `filter` (which of them are found, as RFC 4515 writes it: `(!(title=Guest))`) and `others` (up to 8 more servers, asked too where the directory refers to them, each encrypted as `server` is unless it says otherwise or is on port 636, which is `tls`, and never less: `dc2.contoso.example:389` is `tls` on port 636 where `server` is. Ports 389 and 636 are one server's: whichever the directory gives for it, it's asked as it's written here). `signIn` says how it's signed in to: `password`, `domain` (the person's Windows account, by Kerberos or NTLM) or `certificate`; without it or `user`, it isn't. `user` is who signs in, `{email}` and `{user}` (its part before the @) being the person's: `uid={user},ou=people,dc=contoso,dc=example`; left out, they type it. The password, or the certificate, is always theirs to give, once, in **File › Options › Mail › Directories**: until then that directory isn't asked. In a domain's profile, they're for who has an account of it. One that can't be read as it's written is left out. |
| `signature` | A template: `{name}`, `{title}`, `{department}`, `{phone}`, `{mobile}`, `{office}`, `{company}`, `{email}`. People give their details in File › Info (those not given are filled in from the directory once the account is online: name, title and department by Exchange and Microsoft 365, on Microsoft 365 once the person has allowed searching the directory, which the Address Book offers; and all of them by an LDAP directory that lists the person's address, but one asked without encryption, whose answer anyone on the way could change); a line whose details are all missing goes, in `html` too (up to a `<br>`, or a paragraph or table row of its own). `text` and `html` (either), `name`, `locked` (it can't be changed or removed, nor another made the default), `newMessages` and `replies` (it's the default for them; `true` unless said). Unlocked, it's put in once, and again only when the profile's changes. |
| `signatures` | The signatures of some accounts alone, before `signature`: a list, each as `signature` is, with `accounts`, the addresses it's for (`*` stands for anything: `*-team@contoso.example`). The first that names an account is its; a domain's profile's go before the top's. For a team's mailbox that signs with the team's name, say. |
| `details` | What the organisation knows of the person, for the signature: `name`, `title`, `department`, `phone`, `mobile`, `office`, `company`, in the profile for everyone. Most often given person by person, as the named values below. What they give in File › Info goes first, unless the signature is locked; a directory is asked only for what neither gives (what it answered before stays the person's, until they clear it). |
| `disclaimer` | A notice under every message sent from the domain's accounts, meeting invitations and answers included (`text`, and `html` for formatted mail), added as it's sent: before it's signed or encrypted, and never in the message being written, where it could be taken out. A reaction, which is its emoji alone, goes without it. |
| `templates` | Templates for everyone (`title`, and `text` or `html` or both; at most 200), listed first under **My templates** on a message's ribbon and put into a message as the person's own are, but not changed or deleted there; one of the person's can't take a title of theirs. A domain's profile's come after the top's, each title once. |
| `profiles` | More institutions in one file, each with `domains` (and one `default`), and any key above but `profiles`. |

### Several institutions

An account follows its domain's profile (else the top of the file): its servers, signature and
disclaimer. What is the window's alone follows the top, then the profile marked `default`. A
setting locked in the profile of any of the person's domains stays locked; of the policies
(`updates`, `requireEncryption`, `certificateExceptions`, `onlyOrganisationDomains`, `lookups`)
the strictest wins.

## The named values

Group Policy, and a macOS configuration profile, can set the profile whole (`Profile`, its JSON;
or `ProfileFile`, a file's full path) and these, each over it:

| Name | Type | |
|---|---|---|
| `Profile` | text (lines) | The profile's JSON. |
| `ProfileFile` | text | The full path of a profile file (only administrators should be able to change it). |
| `Organisation`, `Contact` | text | The organisation's name, and who to ask. |
| `Updates` | text | `off`, `stable` or `on`, locked. |
| `RequireEncryption` | number (1) | As `requireEncryption`. |
| `CertificateExceptions` | number (0) | As `certificateExceptions: false`. |
| `WebPictures` | number (0) | Pictures from the web never load by themselves, for no sender: locked. |
| `AIAgents` | text | `off`, `read` (read only), `ask` (each command asked for, none let run without asking): locked. |
| `AccountAddress`, `AccountName` | text | As `accounts.preset`'s `address` and `name`. |
| `SignatureName`, `SignatureTitle`, `SignatureDepartment`, `SignaturePhone`, `SignatureMobile`, `SignatureOffice`, `SignatureCompany` | text | As `details`; one left empty is passed over. |

The last two rows are each person's: set them for the user (`HKCU`, by Group Policy Preferences or a
logon script; a user's configuration profile on macOS). One set for the computer goes over it, so
leave there what each person has their own of.

A macOS configuration profile may also carry the profile's own keys (`settings`, `accounts`,
`signature`…) as keys of its own, as the sample does.

## What it can't do

- Locks hold in MailCraft on this computer. Someone with an administrator's rights, a portable
  copy, or another mail program isn't bound by them; what must hold everywhere (a disclaimer, no
  mail leaving unencrypted) belongs on the mail server too.
- A signature in the message being written can be edited there, as any text; the disclaimer,
  added as the message is sent, can't.
- No password, and no certificate, is ever set by a profile.
