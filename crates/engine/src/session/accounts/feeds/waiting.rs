//! Feeds that wait for the user: a web page's address, with several feeds to choose from, and a
//! server that wants a user name and password.

use mailcraft_model::Secret;
use mailcraft_model::feed::{FeedSource, FoundFeed};
use mailcraft_model::site::origin_of;

use super::*;

/// The longest user name and password taken.
const USER_MAX: usize = 300;
const PASSWORD_MAX: usize = 4096;
/// The feeds whose passwords the app has still to forget, and the largest list of them read back.
const PASSWORDS_LEFT: &str = "feed-passwords-left.json";
const PASSWORDS_LEFT_MAX: u64 = 16 << 20;

impl Session {
    /// A feed the user just added, or signed in to, that waits for them: each said once.
    pub fn take_feed_waiting(&mut self) -> Option<String> {
        let id = self.feeds.ask.pop()?;
        self.feeds.list.iter().any(|f| f.id == id && !f.waits.is_nothing()).then_some(id)
    }

    /// Whether a portable copy was asked to keep the password of feed `id` on this computer
    /// (as it was signed in to, or it was there as it started): asked again, its box starts ticked.
    pub fn feed_remembered(&self, id: &str) -> bool {
        self.feeds.remembered.get(id).copied().unwrap_or(false)
    }

    /// A server answered feed `id` with a password sent that wasn't given since MailCraft started:
    /// it was kept.
    pub(super) fn feed_password_was_kept(&mut self, id: &str) {
        if self.portable && self.feeds.list.iter().any(|f| f.id == id && !f.user.is_empty()) {
            self.feeds.remembered.entry(id.to_string()).or_insert(true);
        }
    }

    /// The address of a feed never read gives a web page, which says its site has the feeds
    /// `found`: the one there is, followed; several, for the user to choose. Why, if neither.
    pub(super) fn feeds_found(&mut self, account: &str, id: &str, mut found: Vec<FoundFeed>) -> Option<String> {
        found.retain(|x| feed_link(&x.url).as_ref() == Some(&x.url));
        // What's found on a page isn't looked in too.
        let deeper = self.feeds.list.iter().any(|f| f.id == id && !f.page.is_empty() && f.page != f.url);
        found.retain(|_| !deeper);
        let none = found.is_empty();
        found.retain(|x| !self.feeds.list.iter().any(|f| f.url == x.url));
        if found.is_empty()
            && !deeper
            && let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id)
        {
            // Read again by itself once a day, no oftener ([`Session::feeds_due`]).
            f.page.clone_from(&f.url);
        }
        if none {
            return Some("that address gives a web page that names no feed: look on it for a link called RSS, Atom or feed".into());
        }
        match found.as_slice() {
            [] => return Some("you follow the feeds of that site already".into()),
            [one] => {
                let url = one.url.clone();
                self.read_found(account, id, url);
            }
            _ => {
                if let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id) {
                    f.found = found;
                    f.waits = FeedWait::Choice;
                    f.error = None;
                }
                self.ask_about(id);
            }
        }
        None
    }

    /// Feed `id`, at a web page's address, read from `url` instead, which that page gives. The
    /// sign-in is for the page's server: at another (its scheme, host or port), the page's choice
    /// and not the user's, it's forgotten, and the user asked again if that one wants it.
    fn read_found(&mut self, account: &str, id: &str, url: String) {
        let was = self.feeds.list.iter().find(|f| f.id == id && !f.user.is_empty() && origin_of(&f.url) != origin_of(&url)).map(|f| f.source());
        if let Some(was) = was {
            // Under the address it was kept for, while that's known.
            self.forget_feed_password(was);
            self.feeds.remembered.remove(id);
            if let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id) {
                f.user.clear();
            }
        }
        if let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id) {
            f.page = std::mem::replace(&mut f.url, url);
            f.found.clear();
            (f.waits, f.error) = (FeedWait::Nothing, None);
        }
        self.feeds.reading.remove(id);
        self.fetch_feed(account, id);
    }

    /// Follow the feed at `url`, one of those found on the page `feed` is at.
    pub fn choose_feed(&mut self, feed: &str, url: &str) -> CmdResult {
        let f = self.feed_named(feed)?;
        if !f.found.iter().any(|x| x.url == url) {
            return Err(CmdError::Params("that isn't one of the feeds found there".into()));
        }
        if self.feeds.list.iter().any(|x| x.url == url) {
            return Err(CmdError::Params("you follow that feed already".into()));
        }
        if self.feed_in_the_clear(url) {
            return Err(CmdError::Params(crate::session::organisation::ENCRYPTION_REQUIRED.into()));
        }
        let id = f.id.clone();
        let account = self.feeds_account().map(str::to_string).unwrap_or_default();
        self.feeds.by_hand.insert(id.clone());
        self.read_found(&account, &id, url.to_string());
        self.save_feeds();
        Ok(serde_json::json!({"feed": id, "url": url}))
    }

    /// The server of feed `id` wants a user name and password, or (`refused`) others.
    pub(super) fn feed_wants_sign_in(&mut self, id: &str, refused: bool) {
        let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id) else { return };
        f.waits = FeedWait::SignIn;
        f.error = refused.then(|| "the feed's server didn't take the user name and password".into());
        // Its password isn't here (a portable copy started again): asked for, as an account's is.
        if !f.user.is_empty() && !refused {
            self.feeds.by_hand.insert(id.to_string());
        }
        self.ask_about(id);
    }

    fn ask_about(&mut self, id: &str) {
        if self.feeds.by_hand.remove(id) && !self.feeds.ask.iter().any(|a| a == id) {
            self.feeds.ask.push(id.to_string());
        }
    }

    /// Sign in to a feed as `user`, and read it. The password goes to the feed's own server
    /// alone; `remember` is a portable copy's, as an account's is.
    pub fn sign_in_feed(&mut self, feed: &str, user: &str, password: &str, remember: Option<bool>) -> CmdResult {
        let (id, was) = self.feed_named(feed).map(|f| (f.id.clone(), f.source()))?;
        let user = user.trim();
        // HTTP parts the name from the password with a colon (RFC 7617).
        if user.is_empty() || user.len() > USER_MAX || user.contains(':') || user.chars().any(char::is_control) {
            return Err(CmdError::Params("that can't be a user name for a feed: it's empty, too long, or has a colon in it".into()));
        }
        if password.is_empty() || password.len() > PASSWORD_MAX || password.chars().any(char::is_control) {
            return Err(CmdError::Params("a password is needed".into()));
        }
        if self.feed_in_the_clear(&was.url) {
            return Err(CmdError::Params(crate::session::organisation::ENCRYPTION_REQUIRED.into()));
        }
        // Before anything's changed: one refused leaves the feed signed in to as it was.
        if self.feeds.list.iter().any(|f| f.id == id && f.waits == FeedWait::Choice) {
            return Err(CmdError::Params("choose which of the site's feeds it is first".into()));
        }
        let account = self.feeds_account().map(str::to_string).unwrap_or_default();
        let now = FeedSource { user: user.to_string(), ..was.clone() };
        if was.user != now.user {
            self.forget_feed_password(was);
        }
        if let Some(f) = self.feeds.list.iter_mut().find(|f| f.id == id) {
            f.user.clone_from(&now.user);
            (f.waits, f.error) = (FeedWait::Nothing, None);
        }
        let remember = remember.filter(|_| self.portable);
        self.feeds.remembered.insert(id.clone(), remember == Some(true));
        self.jobs.push(Job::FeedPassword { feed: now, password: Secret(password.to_string()), remember });
        self.feeds.by_hand.insert(id.clone());
        self.feeds.reading.remove(&id);
        self.fetch_feed(&account, &id);
        self.save_feeds();
        Ok(serde_json::json!({"feed": id}))
    }

    /// A feed's password forgotten, when it had one.
    pub(super) fn forget_feed_password(&mut self, feed: FeedSource) {
        if !feed.user.is_empty() {
            self.jobs.push(Job::FeedPassword { feed, password: Secret(String::new()), remember: None });
        }
    }

    /// The passwords of `feeds`, to be forgotten where there's no keychain (the command line):
    /// kept in the data folder for the app, which forgets them as it next opens
    /// ([`Session::forget_feed_passwords_left`]). Never the passwords themselves.
    pub fn leave_feed_passwords(&self, feeds: Vec<FeedSource>) -> Result<(), String> {
        let store = self.store.as_ref().ok_or("there's no data folder")?;
        let mut left: Vec<FeedSource> = store.load_doc_at_most(PASSWORDS_LEFT, PASSWORDS_LEFT_MAX).map_err(|e| e.to_string())?;
        for f in feeds {
            if !left.contains(&f) {
                left.push(f);
            }
        }
        store.save_doc(PASSWORDS_LEFT, &left).map_err(|e| e.to_string())
    }

    /// The app has opened: the passwords the command line couldn't forget are forgotten.
    pub fn forget_feed_passwords_left(&mut self) {
        let Some(store) = self.store.clone() else { return };
        let left = match store.load_doc_at_most::<Vec<FeedSource>>(PASSWORDS_LEFT, PASSWORDS_LEFT_MAX) {
            Ok(left) if left.is_empty() => return,
            Ok(left) => left,
            Err(e) => return log::warn!("the feeds' passwords to forget couldn't be read: {e}"),
        };
        for feed in left {
            self.forget_feed_password(feed);
        }
        if let Err(e) = store.save_doc(PASSWORDS_LEFT, &Vec::<FeedSource>::new()) {
            // Forgotten once more the next time: one given since would be asked for again.
            log::warn!("the feeds' passwords forgotten couldn't be noted: {e}");
        }
    }
}
