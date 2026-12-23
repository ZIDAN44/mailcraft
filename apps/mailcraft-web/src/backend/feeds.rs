//! News feeds (issue #543) read by the page itself. The browser lets it read only a server that
//! says it may be read by pages (CORS); a password is kept while the page is open, no longer.

use mailcraft_engine::mime::feed::{Gave, read_address};
use mailcraft_engine::model::Secret;
use mailcraft_engine::model::feed::{FeedRead, FeedSource, MAX_FEED_BYTES};
use mailcraft_engine::model::site::origin_of;
use mailcraft_jmap::Http as _;

use super::*;

/// A feed's password, and what it's for: its server's origin and the user name there.
pub(super) struct Kept {
    origin: String,
    user: String,
    password: String,
}

/// Keep a feed's password, or (an empty one) forget it.
pub(super) fn keep_password(sh: &Rcs, feed: &FeedSource, password: Secret) {
    let kept = &mut sh.borrow_mut().feed_passwords;
    match origin_of(&feed.url) {
        Some(origin) if !password.0.is_empty() => {
            kept.insert(feed.id.clone(), Kept { origin, user: feed.user.clone(), password: password.0 });
        }
        _ => {
            kept.remove(&feed.id);
        }
    }
}

/// The `Authorization` for `feed`: its own server's and user's, or none.
fn authorization(sh: &Rcs, feed: &FeedSource) -> Option<String> {
    let sh = sh.borrow();
    let k = sh.feed_passwords.get(&feed.id).filter(|k| k.user == feed.user && origin_of(&feed.url).as_ref() == Some(&k.origin))?;
    Some(format!("Basic {}", mailcraft_engine::model::base64::encode(format!("{}:{}", k.user, k.password).as_bytes())))
}

pub(super) async fn fetch(sh: Rcs, account: String, feed: FeedSource, asked: u64) {
    let auth = authorization(&sh, &feed);
    let request = mailcraft_jmap::Request::get(&feed.url, MAX_FEED_BYTES);
    let answer = match &auth {
        // A redirect isn't followed with it: the password is for this server.
        Some(a) => Fetch::staying().send(request.header("Authorization", a)).await,
        None => Fetch::default().send(request).await,
    };
    let failed = |error: String| FeedRead::Failed { error };
    let read = match answer {
        Ok(resp) if (200..300).contains(&resp.status) => match read_address(&resp.body, "", &feed.url) {
            Ok(Gave::Feed(feed)) => FeedRead::Read { feed, etag: String::new(), modified: String::new() },
            Ok(Gave::Page(found)) => FeedRead::Page { found },
            Err(e) => failed(e.why().to_string()),
        },
        Ok(resp) if resp.status == 401 => FeedRead::SignIn { refused: auth.is_some() },
        Ok(resp) => failed(FeedRead::refusal(resp.status)),
        Err(_) => failed("the feed's server doesn't let web pages read it; the desktop app can".to_string()),
    };
    emit(&sh, Event::FeedFetched { account, feed: feed.id, asked, read });
}
