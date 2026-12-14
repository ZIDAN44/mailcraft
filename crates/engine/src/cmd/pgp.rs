//! Commands: OpenPGP (File › Info › Security): the account's own keys and its correspondents'.

use super::*;

/// What a key is, as the commands answer.
fn show(i: &mailcraft_pgp::KeyInfo) -> Value {
    json!({
        "name": i.name, "emails": i.emails, "fingerprint": i.fingerprint, "keyId": i.key_id, "created": i.created,
        "expires": i.expires, "revoked": i.revoked, "encrypts": i.encrypts, "signs": i.signs, "algorithm": i.algorithm,
    })
}

/// A file's bytes given as `data` (the browser's picker), else read from `path`.
fn file(v: &Value, max: usize) -> Result<Vec<u8>, CmdError> {
    if let Some(data) = p::bytes(v, "data", max)? {
        return Ok(data);
    }
    let path = p::req_str(v, "path")?.trim().to_string();
    read_capped(&path, max as u64)
}

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        CommandSpec::new("pgp.import", "Import OpenPGP key", "File › Info › Security", |s, v| {
            let account = account_param(s, v)?;
            let passphrase = p::str(v, "passphrase").unwrap_or_default().to_string();
            let data = file(v, 1 << 20)?;
            s.import_pgp_key_data(&account, data, &passphrase)
        }).on_shown_account()
        .params(r#"{"path": string (a secret key file: .asc, .gpg, .key), "data"?: [bytes] (the file itself, in place of path), "passphrase"?: string, "account"?: string}"#)
        .asks(),
        CommandSpec::new("pgp.keys", "OpenPGP keys", "File › Info › Security", |s, v| {
            let account = account_param(s, v)?;
            let settings = s.pgp_settings(&account);
            Ok(json!({
                "inUse": s.pgp_key(&account).as_ref().map(show),
                "older": s.pgp_older_keys(&account).iter().map(show).collect::<Vec<_>>(),
                "known": settings.known.len(),
                "autocrypt": !settings.no_autocrypt,
            }))
        }).agents_free(READS).on_shown_account()
        .params(r#"{"account"?: string}"#),
        CommandSpec::new("pgp.forget", "Remove OpenPGP key", "File › Info › Security", |s, v| {
            let account = account_param(s, v)?;
            s.forget_pgp_key(&account, p::req_str(v, "fingerprint")?)
        }).on_shown_account()
        .params(r#"{"fingerprint": string (of one of the account's keys, from pgp.keys; its key ID will do), "account"?: string}"#)
        .asks(),
        CommandSpec::new("pgp.use", "Use for sending", "File › Info › Security", |s, v| {
            let account = account_param(s, v)?;
            s.use_pgp_key(&account, p::req_str(v, "fingerprint")?)
        }).on_shown_account()
        .params(r#"{"fingerprint": string (an older key's, from pgp.keys), "account"?: string}"#)
        .asks(),
        CommandSpec::new("pgp.options", "OpenPGP options", "File › Info › Security", |s, v| {
            let account = account_param(s, v)?;
            s.set_pgp_options(&account, p::bool(v, "autocrypt"))
        }).on_shown_account()
        .params(r#"{"autocrypt"?: bool (send the account's public key with its mail, so answers can be encrypted), "account"?: string}"#)
        .asks(),
        CommandSpec::new("pgp.importPublic", "Import someone's key", "File › Info › Security", |s, v| {
            let account = account_param(s, v)?;
            let data = file(v, 8 << 20)?;
            s.import_public_keys_data(&account, &data)
        }).on_shown_account()
        .params(r#"{"path": string (a public key file, armored or binary, one key or many), "data"?: [bytes], "account"?: string}"#)
        .asks(),
        CommandSpec::new("pgp.importAttached", "Import key", "Reading pane › Attachments", |s, v| {
            let index = p::u64(v, "index").ok_or_else(|| CmdError::Params("`index`: which attachment".into()))?;
            let data = s.attachment_bytes(usize::try_from(index).unwrap_or(usize::MAX))?;
            let (account, sender) = s
                .reading
                .as_ref()
                .map(|r| (r.key.account.clone(), r.parsed.as_ref().map(|p| p.from.email.clone()).unwrap_or_default()))
                .ok_or_else(|| CmdError::Disabled("open a message first".into()))?;
            s.import_attached_keys(&account, &data, &sender)
        })
        .on_open_message()
        .params(r#"{"index": number (an attached key file of the open message: kept for its sender's address alone, not confirmed; not for agents)}"#)
        .asks(),
        CommandSpec::new("pgp.known", "People's OpenPGP keys", "File › Info › Security", |s, v| {
            let account = account_param(s, v)?;
            let now = s.clock.now;
            let known: Vec<Value> = s
                .pgp_settings(&account)
                .known
                .iter()
                .map(|(email, k)| {
                    json!({
                        "email": email,
                        "from": k.from,
                        "seen": k.seen,
                        "canEncrypt": k.info.encryptable(now).is_ok(),
                        "key": show(&k.info),
                        "confirmed": k.trusted(),
                        "offered": k.offered.as_ref().map(|o| show(&o.info)),
                    })
                })
                .collect();
            Ok(json!({ "known": known }))
        }).agents_free(READS).on_shown_account()
        .params(r#"{"account"?: string}"#),
        // The user's own comparison of a key's fingerprint with its owner's: never an agent's
        // (refused to them outright, `agents::USERS_ONLY`).
        CommandSpec::new("pgp.confirmKnown", "Confirm key", "Reading pane › Signature", |s, v| {
            let account = account_param(s, v)?;
            s.confirm_known_key(&account, p::req_str(v, "email")?, p::req_str(v, "fingerprint")?)
        })
        .on_shown_account()
        .params(r#"{"email": string, "fingerprint": string (as the user compared it with its owner's), "account"?: string}"#),
        CommandSpec::new("pgp.forgetPublic", "Forget someone's key", "File › Info › Security", |s, v| {
            let account = account_param(s, v)?;
            s.forget_public_key(&account, p::req_str(v, "email")?)
        }).on_shown_account()
        .params(r#"{"email": string, "account"?: string}"#)
        .asks(),
    ]
}
