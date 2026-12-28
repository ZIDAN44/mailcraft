//! A session as it starts: every field's first value, and what it reads from the cache.

use super::*;

impl Session {
    /// A session over a cache. Remote accounts get a `Start` job (password from the keychain).
    pub fn open(store: Option<Store>, clock: Clock) -> Session {
        let mut s = Session {
            store,
            accounts: Vec::new(),
            view: View::Empty,
            filter: ListFilter::All,
            search: None,
            search_folder: None,
            server_search: None,
            searches: 0,
            recent_in_memory: Vec::new(),
            showing_more: None,
            ask_password: Vec::new(),
            ask_certificate: Vec::new(),
            asked_certificate: HashSet::new(),
            ask_graph: Vec::new(),
            asked_graph: HashSet::new(),
            provider_servers: HashMap::new(),
            account_check: None,
            checks: 0,
            asked_password: HashSet::new(),
            gone_ids: HashSet::new(),
            remembered: HashSet::new(),
            list: Vec::new(),
            threads: Vec::new(),
            nav: Default::default(),
            selection: Vec::new(),
            focus: None,
            anchor: None,
            chosen: Vec::new(),
            stood_in: Vec::new(),
            named_elsewhere: HashMap::new(),
            heading: None,
            folder_folds: None,
            reading: None,
            windows: Vec::new(),
            sources: Vec::new(),
            compose: None,
            composes: Vec::new(),
            sent_away: Vec::new(),
            saving: Vec::new(),
            sealing: Vec::new(),
            unkept_on_close: false,
            keys_coming: HashSet::new(),
            quiet_saves: HashSet::new(),
            templates: Arc::default(),
            templates_shown: Arc::default(),
            drafted: writing::DraftedMemo::default(),
            prefs: Prefs::default(),
            mail_words: pim::invite::MailWords::default(),
            clock,
            notices: Vec::new(),
            filed: Vec::new(),
            opened_file: None,
            opened_files: Vec::new(),
            undo: Vec::new(),
            undo_given: 0,
            revision: 0,
            pim_revision: 0,
            outbox: Vec::new(),
            flushed: BTreeSet::new(),
            sent_indexes: HashMap::new(),
            undo_holds: Vec::new(),
            jobs: Vec::new(),
            told_categories: None,
            cache: HashMap::new(),
            cache_order: Vec::new(),
            echoes: mailboxes::Echoes::default(),
            reported_counts: HashMap::new(),
            counts_stale: HashSet::new(),
            marks_deferred: BTreeMap::new(),
            pending_marks: BTreeMap::new(),
            cache_limit: CACHE_MESSAGES,
            contacts: None,
            contacts_at: 0,
            contacts_kept: None,
            directory: pim::Directory::default(),
            photos: photos::Photos::default(),
            contacts_built: 0,
            senders: None,
            smime: HashMap::new(),
            smime_own: HashMap::new(),
            trust_roots: Vec::new(),
            opened: security::Opened::default(),
            sender_confirmed: HashSet::new(),
            opening: HashSet::new(),
            decrypt_errors: HashMap::new(),
            stale_decrypts: HashMap::new(),
            protecting: HashMap::new(),
            revocation: Default::default(),
            cards: Default::default(),
            pgp: Default::default(),
            seen_uid: HashMap::new(),
            moved_in: changing::MovedIn::default(),
            subject_sent: VecDeque::new(),
            sent_here: changing::MovedIn::default(),
            reply_watches: Vec::new(),
            draft_follow_ups: Vec::new(),
            moved_at: 0,
            work_read: HashMap::new(),
            work_asked: HashMap::new(),
            work_requests: 0,
            transfers: Vec::new(),
            folder_copy: None,
            rule_copies: Vec::new(),
            rule_copies_saved: Vec::new(),
            archiving: None,
            exporting: None,
            auto_archiving: Default::default(),
            arrived_invites: Vec::new(),
            arriving: mailboxes::Arriving::default(),
            replaced: Vec::new(),
            tidy_waiting: Vec::new(),
            new_mail: Vec::new(),
            came_in: Vec::new(),
            rules: Vec::new(),
            snoozes: Vec::new(),
            snoozes_looked: organize::SnoozesLooked::default(),
            #[cfg(test)]
            snooze_looks: 0,
            focus_other: false,
            pictures: HashMap::new(),
            pictures_for: BTreeSet::new(),
            discovered: HashMap::new(),
            held: HashMap::new(),
            oauth_available: Vec::new(),
            portable: false,
            jmap_only: false,
            print_fonts: None,
            print_fallbacks: Vec::new(),
            print_typeface: None,
            print_paper: mailcraft_print::Paper::A4,
            handed: Vec::new(),
            last_handed: 0,
            open_urls: Vec::new(),
            open_pages: Vec::new(),
            event_account: None,
            for_agent: std::cell::Cell::new(false),
            agents_wrote: Vec::new(),
            agents_had_decrypted: false,
            agents_at: None,
            pim: HashMap::new(),
            pim_unread: HashSet::new(),
            todo: pim::TodoMail::default(),
            free_busy: Default::default(),
            recipient_groups: Default::default(),
            docs_unread: HashSet::new(),
            module: pim::Module::Mail,
            module_windows: Vec::new(),
            module_raised: None,
            cal_mode: pim::CalMode::Week,
            cal_day: None,
            free_slot: None,
            search_state: Default::default(),
            shown: 0,
            body: Default::default(),
            importing: Imports::default(),
            feeds: Default::default(),
            send_receive: SendReceive::default(),
            reading_scroll: None,
            indexing: Default::default(),
            compaction: Compaction::default(),
            read_due: None,
            read_on_leave: None,
            registry: Arc::new(crate::cmd::registry()),
            // Compose ids also name Outbox entries, which outlive a session: start from the clock.
            next_id: u64::try_from(clock.now.max(0)).unwrap_or(0).saturating_mul(1000),
            seed: (clock.now as u64) ^ 0x9E37_79B9_7F4A_7C15 ^ process_random(),
            build_sha: None,
            updates_stable_only: false,
            organisation: std::sync::Arc::default(),
            org: crate::policy::Effective::default(),
            update: UpdateCheck::NotAsked,
        };
        if let Some(store) = s.store.clone() {
            match store.load_doc(RULES_DOC) {
                Ok(r) => s.rules = r,
                Err(e) => {
                    log::warn!("the rules couldn't be read: {e}");
                    s.docs_unread.insert(RULES_DOC);
                    s.notice("Your rules couldn't be read: changes to them won't be saved", true);
                }
            }
            match store.load_doc(SNOOZES_DOC) {
                Ok(z) => s.snoozes = z,
                Err(e) => {
                    log::warn!("snoozed mail couldn't be read: {e}");
                    s.docs_unread.insert(SNOOZES_DOC);
                    s.notice("Snoozed mail couldn't be read: changes to it won't be saved", true);
                }
            }
            match store.load_doc::<Vec<(u64, MessageKey, Flag)>>(PENDING_MARKS) {
                Ok(marks) => s.pending_marks = marks.into_iter().map(|(id, k, f)| (id, (k, f))).collect(),
                Err(e) => {
                    // The Replied and Forwarded flags replies in the Outbox owe: ones owed from
                    // now on are set if they go before MailCraft closes, but never saved over it.
                    // Said, as for the rules and the snoozed mail: what they answer may never show
                    // as answered.
                    log::warn!("the flags owed by replies in the Outbox couldn't be read: {e}");
                    s.docs_unread.insert(PENDING_MARKS);
                    s.notice("What replies waiting in the Outbox answer couldn't be read: that mail may not be marked as answered", true);
                }
            }
            match store.load_doc::<Vec<changing::ReplyWatch>>(changing::REPLY_WATCHES) {
                Ok(w) => s.reply_watches = changing::sound_watches(w),
                Err(e) => {
                    // Mail sent with a follow-up flag: its copy may not be flagged, or a reply
                    // mark it complete. Kept as it is on the disk.
                    log::warn!("the mail sent waiting for a reply couldn't be read: {e}");
                    s.docs_unread.insert(changing::REPLY_WATCHES);
                    s.notice("The mail sent to follow up couldn't be read: a reply to it won't mark it complete", true);
                }
            }
            match store.load_doc::<Vec<organize::RuleCopy>>(organize::RULE_COPIES) {
                Ok(c) => {
                    s.rule_copies = organize::sound_copies(c);
                    s.rule_copies_saved = s.rule_copies.clone();
                }
                Err(e) => {
                    // Mail rules were copying when MailCraft closed: it stays where it is.
                    log::warn!("the mail rules were copying couldn't be read: {e}");
                    s.docs_unread.insert(organize::RULE_COPIES);
                }
            }
            match store.load_doc::<Vec<Template>>(writing::TEMPLATES_DOC) {
                Ok(t) => {
                    s.templates = Arc::new(writing::sound_templates(t));
                    s.templates_changed();
                }
                Err(e) => {
                    // Kept as they are on the disk; changes to them can't be kept meanwhile.
                    log::warn!("the templates couldn't be read: {e}");
                    s.docs_unread.insert(writing::TEMPLATES_DOC);
                }
            }
            match store.load_doc::<Vec<changing::DraftFollowUp>>(changing::DRAFT_FOLLOW_UPS) {
                Ok(d) => s.draft_follow_ups = changing::sound_drafts(d),
                Err(e) => {
                    // A draft opened again goes without its follow-up; kept as it is on the disk.
                    log::warn!("the drafts' follow-ups couldn't be read: {e}");
                    s.docs_unread.insert(changing::DRAFT_FOLLOW_UPS);
                }
            }
        }
        s.load_accounts();
        for id in s.accounts.iter().map(|a| a.config.id.clone()).collect::<Vec<_>>() {
            s.mark_role(&id, FolderRole::Junk);
            s.read_drafts(&id);
        }
        s.refresh_outbox();
        s.restore_unsent();
        s.load_pim();
        s.load_smime();
        // Once the accounts' certificates and keys are known.
        s.hold_plain_kept_drafts();
        s.view = s.default_view();
        s.refresh_list();
        s
    }

    /// A session with no cache (tests, previews).
    pub fn blank() -> Session {
        Session::open(None, Clock::default())
    }
}
