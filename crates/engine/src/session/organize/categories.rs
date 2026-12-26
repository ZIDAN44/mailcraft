//! Categories, as Outlook's Color Categories: a list of names and colours, each kept on the
//! server as an IMAP keyword. Keywords for new categories are made as Thunderbird makes its
//! tags' (issue #28), a category's keyword can be seen and set (`$label6` to match SOGo), and a
//! keyword on a message that isn't in the list shows as a category too, named from the keyword,
//! until it's added to the list (Outlook's "not in the Master Category List").

use mailcraft_model::organize::keywords::{self, check_keyword, is_system_keyword};
use mailcraft_model::organize::{Category, RuleAction};

use super::*;

/// The most categories in the list.
const CATEGORIES_MAX: usize = 200;
/// The longest category name.
const NAME_MAX: usize = 60;

/// The colour a category gets from its name when none was chosen: the same every time, so an
/// event's category from the server and a keyword not in the list keep theirs.
pub(crate) fn color_from_name(name: &str) -> u8 {
    let h = name.trim().to_lowercase().bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ u32::from(b));
    u8::try_from(h % 8).unwrap_or(0)
}

/// A name checked for a list (categories, Quick Steps, Search Folders): trimmed, not empty, at
/// most `max` characters, no control characters. `what` is what it names ("a category").
pub(super) fn checked_name<'n>(name: &'n str, max: usize, what: &str) -> Result<&'n str, CmdError> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > max || name.chars().any(char::is_control) {
        return Err(CmdError::Params(format!("{what} needs a name (up to {max} characters)")));
    }
    Ok(name)
}

impl Session {
    /// The categories a new profile starts with, still as they started (English, issue #235),
    /// named in the window's language ([`crate::MailWords::categories`]): their keywords, and
    /// so the mail they're on, stay. Any one changed, renamed or taken away, they're the user's
    /// and are left as they are. Whether they were renamed.
    pub fn name_default_categories(&mut self) -> bool {
        let defaults = mailcraft_model::organize::default_categories();
        if self.prefs.categories != defaults {
            return false;
        }
        let names = self.mail_words.categories.clone();
        if names.iter().zip(&defaults).all(|(n, d)| *n == d.name) || names.iter().any(|n| n.trim().is_empty()) {
            return false;
        }
        for (c, name) in self.prefs.categories.iter_mut().zip(names) {
            c.name = name.trim().chars().take(100).collect();
        }
        true
    }

    /// The category called `name` (any case).
    pub fn category(&self, name: &str) -> Option<&Category> {
        self.prefs.categories.iter().find(|c| c.name.eq_ignore_ascii_case(name.trim()))
    }

    /// The category in the list with this keyword (any case).
    pub fn category_with_keyword(&self, keyword: &str) -> Option<&Category> {
        self.prefs.categories.iter().find(|c| c.keyword.eq_ignore_ascii_case(keyword))
    }

    /// What a keyword that isn't in the list shows as: a readable name made from it
    /// (`r=c3=bcckfrage` → `rückfrage`) and a colour from that name.
    pub fn unlisted_category(keyword: &str) -> Category {
        let name = keywords::readable(keyword);
        let color = color_from_name(&name);
        Category { name, keyword: keyword.to_string(), color }
    }

    /// The categories a message carries: those in the list, in the order the user keeps them,
    /// then its other keywords (not system ones) as [unlisted categories](Self::unlisted_category).
    pub fn categories_of(&self, m: &Summary) -> Vec<Category> {
        let mut out: Vec<Category> = self.prefs.categories.iter().filter(|c| m.flags.has(&c.keyword)).cloned().collect();
        for k in &m.flags.keywords {
            if !is_system_keyword(k) && self.category_with_keyword(k).is_none() {
                out.push(Self::unlisted_category(k));
            }
        }
        out
    }

    /// Whether a message carries a category, in the list or not.
    pub fn is_categorized(&self, m: &Summary) -> bool {
        m.flags.keywords.iter().any(|k| !is_system_keyword(k) || self.category_with_keyword(k).is_some())
    }

    /// Keywords on the messages in the list now that aren't categories in the list, with how
    /// many messages have each, most used first (at most 100).
    pub fn unlisted_keywords(&self) -> Vec<(String, usize)> {
        // Over a list that may be long (the dialog keeps the answer while the list and the
        // categories stay the same): one pass, each keyword lower-cased into the same buffer and
        // looked at once, a new one kept.
        let listed: HashSet<String> = self.prefs.categories.iter().map(|c| c.keyword.to_ascii_lowercase()).collect();
        let mut seen: HashMap<String, (String, usize)> = HashMap::new();
        let mut low = String::new();
        for m in &self.list {
            for k in &m.flags.keywords {
                low.clear();
                low.extend(k.chars().map(|c| c.to_ascii_lowercase()));
                if let Some((_, n)) = seen.get_mut(low.as_str()) {
                    *n += 1;
                } else if seen.len() < 1000 && !listed.contains(low.as_str()) && !is_system_keyword(k) {
                    seen.insert(low.clone(), (k.clone(), 1));
                }
            }
        }
        let mut out: Vec<(String, usize)> = seen.into_values().collect();
        out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_ascii_lowercase().cmp(&b.0.to_ascii_lowercase())));
        out.truncate(100);
        out
    }

    /// Add or remove a category on the selection, by its name in the list or (for one that
    /// isn't in the list) by its keyword.
    pub fn categorize_selection(&mut self, name: Option<&str>, keyword: Option<&str>, on: Option<bool>) -> CmdResult {
        let kw = match (name.filter(|n| !n.trim().is_empty()), keyword.filter(|k| !k.is_empty())) {
            (Some(name), _) => {
                self.category(name).map(|c| c.keyword.clone()).ok_or_else(|| CmdError::Params(format!("no category called {name}")))?
            }
            (None, Some(k)) => {
                if self.category_with_keyword(k).is_none() {
                    check_keyword(k).map_err(|e| CmdError::Params(e.into()))?;
                }
                k.to_string()
            }
            (None, None) => return Err(CmdError::Params("`category` or `keyword` is required".into())),
        };
        self.keyword_selection(&kw, on)
    }

    /// A keyword checked for a category: one that can be one, and no other category's
    /// (`except`: the category being changed).
    fn checked_keyword(&self, keyword: &str, except: Option<&str>) -> Result<String, CmdError> {
        let keyword = keyword.trim();
        check_keyword(keyword).map_err(|e| CmdError::Params(e.into()))?;
        if let Some(other) = self.category_with_keyword(keyword).filter(|c| except.is_none_or(|n| !c.name.eq_ignore_ascii_case(n))) {
            return Err(CmdError::Params(format!("the category {} has that keyword", other.name)));
        }
        Ok(keyword.to_string())
    }

    /// Add a category to the list. Its keyword is the one given (`$label6`, or one another
    /// program uses already) or one made from the name as Thunderbird makes a tag's.
    pub fn add_category(&mut self, name: &str, color: Option<u8>, keyword: Option<&str>) -> CmdResult {
        let name = checked_name(name, NAME_MAX, "a category")?;
        if self.category(name).is_some() {
            return Err(CmdError::Params(format!("there is already a category called {name}")));
        }
        if self.prefs.categories.len() >= CATEGORIES_MAX {
            return Err(CmdError::Params(format!("at most {CATEGORIES_MAX} categories")));
        }
        let keyword = match keyword.map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) => self.checked_keyword(k, None)?,
            None => keywords::new_keyword(name, &self.prefs.categories),
        };
        let color = color.map_or_else(|| u8::try_from(self.prefs.categories.len() % 8).unwrap_or(0), |c| c % 8);
        self.prefs.categories.push(Category { name: name.to_string(), keyword: keyword.clone(), color });
        self.categories_renamed();
        Ok(serde_json::json!({ "created": name, "keyword": keyword, "color": color }))
    }

    /// Put the category last in the list at place `at` instead (the end when past it): one put
    /// back where it was.
    pub(crate) fn place_last_category(&mut self, at: usize) {
        if let Some(c) = self.prefs.categories.pop() {
            let at = at.min(self.prefs.categories.len());
            self.prefs.categories.insert(at, c);
        }
    }

    /// Change a category: its name (rules and Quick Steps that use it follow), colour or
    /// keyword. A new keyword isn't put on mail that has the old one: that mail shows the old
    /// keyword as a category not in the list.
    pub fn edit_category(&mut self, name: &str, new_name: Option<&str>, color: Option<u8>, keyword: Option<&str>) -> CmdResult {
        let at = self
            .prefs
            .categories
            .iter()
            .position(|c| c.name.eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| CmdError::Params(format!("no category called {name}")))?;
        let old = self.prefs.categories.get(at).cloned().ok_or_else(|| CmdError::Params(format!("no category called {name}")))?;
        let new_name = match new_name {
            Some(n) => {
                let n = checked_name(n, NAME_MAX, "a category")?;
                if self.category(n).is_some_and(|c| c.name != old.name) {
                    return Err(CmdError::Params(format!("there is already a category called {n}")));
                }
                n.to_string()
            }
            None => old.name.clone(),
        };
        let keyword = match keyword.map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) if k.eq_ignore_ascii_case(&old.keyword) => old.keyword.clone(),
            Some(k) => self.checked_keyword(k, Some(&old.name))?,
            None => old.keyword.clone(),
        };
        let color = color.map_or(old.color, |c| c % 8);
        let english = self.english_too().into_iter().find(|e| e.keyword == old.keyword).map(|e| e.name);
        // As it was, should the rules not follow: nothing is changed halfway.
        let (categories, quick_steps) = (self.prefs.categories.clone(), self.prefs.quick_steps.clone());
        if let Some(c) = self.prefs.categories.get_mut(at) {
            *c = Category { name: new_name.clone(), keyword: keyword.clone(), color };
        }
        let mut followed = 0usize;
        if new_name != old.name {
            let rename = |actions: &mut Vec<RuleAction>| {
                let mut n = 0;
                for a in actions.iter_mut() {
                    if let RuleAction::Categorize(c) = a
                        && c.eq_ignore_ascii_case(&old.name)
                    {
                        *c = new_name.clone();
                        n += 1;
                    }
                }
                n
            };
            for q in &mut self.prefs.quick_steps {
                followed += rename(&mut q.actions);
            }
            let mut rules = self.rules.clone();
            let mut in_rules = 0;
            for r in &mut rules {
                in_rules += rename(&mut r.actions);
            }
            if in_rules > 0 {
                // The rules as they were but for the category's name: no rule an AI agent makes
                // (found in review: one for every account, the user's, was refused as an agent's
                // new rule, with the category renamed and its rules not).
                let agent = self.for_agent.replace(false);
                let set = self.set_rules(rules);
                self.for_agent.set(agent);
                if let Err(e) = set {
                    (self.prefs.categories, self.prefs.quick_steps) = (categories, quick_steps);
                    return Err(e);
                }
                followed += in_rules;
            }
            for was in std::iter::once(&old.name).chain(&english) {
                self.not_brought_again(was);
            }
            self.rename_on_servers(&old, english.as_deref(), &keyword);
        }
        self.categories_renamed();
        Ok(serde_json::json!({ "name": new_name, "keyword": keyword, "color": color, "followed": followed }))
    }

    /// Forget a category. Messages keep the keyword (another client may still use it), and
    /// show it as a category not in the list.
    pub fn remove_category(&mut self, name: &str) -> CmdResult {
        let before = self.prefs.categories.len();
        let keyword = self.category(name).map(|c| c.keyword.clone());
        let english = self.english_too().into_iter().find(|e| Some(&e.keyword) == keyword.as_ref());
        self.prefs.categories.retain(|c| !c.name.eq_ignore_ascii_case(name.trim()));
        if self.prefs.categories.len() == before {
            return Err(CmdError::Params(format!("no category called {name}")));
        }
        self.not_brought_again(name);
        if let Some(e) = english {
            self.not_brought_again(&e.name);
        }
        self.categories_renamed();
        Ok(serde_json::json!({ "removed": name }))
    }

    /// A category deleted or renamed: it's in the servers' own lists still under this name,
    /// having gone there from here, and would come back from them.
    fn not_brought_again(&mut self, name: &str) {
        self.prefs.categories_brought.insert(name.trim().to_lowercase());
    }

    /// The categories' names changed (one made, renamed or forgotten, a keyword named anew):
    /// a list arranged by them is arranged again, under their names now (issue #456).
    fn categories_renamed(&mut self) {
        if self.prefs.arrange == Arrange::Categories {
            self.refresh_list();
        }
    }

    /// Mail in the category `old`, renamed, has its new name on the servers that keep categories
    /// by name (Exchange, Microsoft 365), where the old one would no longer be the category's: a
    /// default one's (`$label2`), whose keyword isn't made from its name. One whose is stays so
    /// under either name. `english`: the English name mail may have it by too.
    fn rename_on_servers(&mut self, old: &Category, english: Option<&str>, keyword: &str) {
        let made = mailcraft_model::keyword_for(&old.name);
        if made.eq_ignore_ascii_case(keyword) {
            return;
        }
        // The list as it is now before the changes: they're named by it.
        self.tell_categories();
        let accounts: Vec<(String, Vec<String>)> = self
            .accounts
            .iter()
            .filter(|a| keeps_names(a))
            .map(|a| (a.config.id.clone(), a.folders.iter().filter(|f| f.selectable).map(|f| f.path.clone()).collect()))
            .collect();
        for (account, folders) in accounts {
            for folder in folders {
                let here = self.folder_state(&account, &folder);
                let keys: Vec<MessageKey> = here.messages.iter().filter(|m| m.flags.has(&old.keyword)).map(|m| m.key.clone()).collect();
                if keys.is_empty() {
                    continue;
                }
                for was in std::iter::once(made.clone()).chain(english.map(mailcraft_model::keyword_for)) {
                    self.apply_op(&account, Op::SetKeyword { keys: keys.clone(), keyword: was, on: false });
                }
                self.apply_op(&account, Op::SetKeyword { keys, keyword: keyword.to_string(), on: true });
            }
        }
    }

    /// A server's own list of categories (Outlook's, issue #568) put in the user's, each once: one
    /// here by its name keeps its colour, one deleted here stays deleted.
    pub(crate) fn categories_read(&mut self, list: Vec<Category>) {
        let mut added = false;
        let english = self.english_too();
        for c in list {
            // (Sent there by MailCraft itself, before the window's language was chosen.)
            if english.iter().any(|e| e.name.eq_ignore_ascii_case(c.name.trim())) {
                continue;
            }
            if checked_name(&c.name, NAME_MAX, "a category").is_err() || !self.prefs.categories_brought.insert(c.name.trim().to_lowercase()) {
                continue;
            }
            if self.category(&c.name).is_none() && self.prefs.categories.len() < CATEGORIES_MAX {
                added |= self.add_category(&c.name, Some(c.color), None).is_ok();
            }
        }
        if added {
            self.categories_renamed();
        }
    }

    /// A default category named in the window's language is the one of its English name too: mail
    /// put in it before the language was chosen has that on the server. Those names, as categories.
    fn english_too(&self) -> Vec<Category> {
        let list = &self.prefs.categories;
        let named = self.mail_words.categories.iter().zip(mailcraft_model::organize::default_categories());
        named
            .filter(|(word, english)| list.iter().any(|c| c.keyword == english.keyword && c.name == word.trim()))
            .map(|(_, english)| english)
            .filter(|english| self.category(&english.name).is_none())
            .collect()
    }

    /// The category list for the servers that keep mail's by name (Exchange, Microsoft 365),
    /// ahead of anything queued, when it isn't as they last had it.
    pub(crate) fn tell_categories(&mut self) {
        if !self.accounts.iter().any(keeps_names) {
            return;
        }
        let mut list = self.prefs.categories.clone();
        list.extend(self.english_too());
        if self.told_categories.as_ref() == Some(&list) {
            return;
        }
        self.told_categories = Some(list.clone());
        self.jobs.insert(0, Job::Categories { list });
    }

    /// The category list as a file another computer (or a colleague) can import: each
    /// category's name, keyword and colour.
    pub fn categories_file(&self) -> Result<Vec<u8>, CmdError> {
        let doc = serde_json::json!({ "mailcraftCategories": 1, "categories": self.prefs.categories });
        serde_json::to_vec_pretty(&doc).map_err(|e| CmdError::Failed(e.to_string()))
    }

    /// Bring in the categories of a file made by [`Session::categories_file`], so a team uses
    /// the same keywords. A category here by the same name takes the file's colour and keyword
    /// (it was asked for); one whose keyword another category here has is left out and named.
    pub fn import_categories(&mut self, bytes: &[u8]) -> CmdResult {
        if bytes.len() > 1 << 20 {
            return Err(CmdError::Failed("that file is too big for a categories file".into()));
        }
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
        let doc: Value = serde_json::from_slice(bytes).map_err(|_| CmdError::Failed("not a MailCraft categories file".into()))?;
        let list = match (doc.get("mailcraftCategories"), doc.get("categories").and_then(Value::as_array)) {
            (Some(_), Some(list)) => list.clone(),
            _ => return Err(CmdError::Failed("not a MailCraft categories file".into())),
        };
        let (mut added, mut changed, mut skipped) = (0usize, 0usize, Vec::new());
        for v in list.into_iter().take(CATEGORIES_MAX) {
            let Ok(c) = serde_json::from_value::<Category>(v) else {
                skipped.push(String::new());
                continue;
            };
            let r = match self.category(&c.name).map(|h| (h.keyword.clone(), h.color)) {
                Some((k, col)) if k.eq_ignore_ascii_case(&c.keyword) && col == c.color % 8 => continue,
                Some(_) => self.edit_category(&c.name, None, Some(c.color), Some(&c.keyword)).map(|_| changed += 1),
                None => self.add_category(&c.name, Some(c.color), Some(&c.keyword)).map(|_| added += 1),
            };
            if r.is_err() {
                skipped.push(c.name.chars().take(NAME_MAX).collect());
            }
        }
        Ok(serde_json::json!({ "added": added, "changed": changed, "skipped": skipped, "categories": self.prefs.categories.len() }))
    }
}

/// Whether an account's server keeps mail's categories by their names (Exchange, Microsoft 365).
fn keeps_names(a: &AccountState) -> bool {
    a.config.graph.is_some() || a.config.ews.is_some()
}
