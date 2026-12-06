//! People's List view (Outlook's): a table of the columns chosen, sorted by the one clicked, and
//! the settings it keeps.

use super::*;

/// A column the list can show besides the name (Outlook's List view fields).
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Column {
    Company,
    Title,
    Email,
    Business,
    Mobile,
    Home,
    Notes,
    Book,
    Fax,
    BusinessAddress,
    HomeAddress,
    Birthday,
}

impl Column {
    pub const ALL: [Column; 12] = [
        Column::Company,
        Column::Title,
        Column::Email,
        Column::Business,
        Column::Mobile,
        Column::Home,
        Column::Fax,
        Column::BusinessAddress,
        Column::HomeAddress,
        Column::Birthday,
        Column::Notes,
        Column::Book,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Column::Company => "Company",
            Column::Title => "Job title",
            Column::Email => "Email",
            Column::Business => "Business phone",
            Column::Mobile => "Mobile phone",
            Column::Home => "Home phone",
            Column::Notes => "Notes",
            Column::Book => "Address book",
            Column::Fax => "Business fax",
            Column::BusinessAddress => "Business address",
            Column::HomeAddress => "Home address",
            Column::Birthday => "Birthday",
        }
    }

    /// Its share of the width against the others shown.
    fn weight(self) -> f32 {
        match self {
            Column::Email | Column::Notes => 1.4,
            Column::BusinessAddress | Column::HomeAddress => 1.6,
            Column::Birthday => 0.7,
            Column::Book => 1.1,
            _ => 1.0,
        }
    }

    /// What it shows for someone.
    fn text(self, s: &Session, p: &mailcraft_engine::Person) -> String {
        let c = &p.card;
        let phone = |kinds: &[&str]| c.phones.iter().find(|x| kinds.contains(&x.kind.as_str())).map(|x| x.value.clone()).unwrap_or_default();
        match self {
            Column::Company => c.org.clone(),
            Column::Title => c.title.clone(),
            Column::Email => c.emails.first().map(|e| e.value.clone()).unwrap_or_default(),
            Column::Business => phone(&["work", "voice", "pref"]),
            Column::Fax => phone(&["fax"]),
            Column::BusinessAddress => c.addresses.iter().find(|a| a.kind == "work").map(|a| a.one_line()).unwrap_or_default(),
            Column::HomeAddress => c.addresses.iter().find(|a| a.kind == "home").map(|a| a.one_line()).unwrap_or_default(),
            Column::Birthday => birthday_shown(&c.birthday),
            Column::Mobile => phone(&["cell", "mobile"]),
            Column::Home => phone(&["home"]),
            Column::Notes => c.note.lines().next().unwrap_or_default().to_string(),
            Column::Book => {
                s.pim.get(p.account).and_then(|pim| pim.books.iter().find(|b| b.id == p.book)).map(|b| book_name(&b.id, &b.name)).unwrap_or_default()
            }
        }
    }
}

/// What the list shows and how it's sorted (kept with the window's settings).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct ListSettings {
    pub columns: Vec<Column>,
    /// Sorted by this column (`None`: by name).
    pub sort: Option<Column>,
    pub descending: bool,
    /// Names sorted by the last name rather than the first, as each still shows (issue #244);
    /// every view, and the A–Z index.
    pub by_last_name: bool,
}

impl Default for ListSettings {
    fn default() -> Self {
        ListSettings {
            columns: vec![Column::Company, Column::Title, Column::Email, Column::Business, Column::Mobile],
            sort: None,
            descending: false,
            by_last_name: false,
        }
    }
}

/// Outlook's Sort by for people: by first name (the name as it shows) or by last name.
pub fn sort_menu(ui: &mut Ui, list: &mut ListSettings) {
    for (last, label) in [(false, "First name"), (true, "Last name")] {
        if ui.radio(list.by_last_name == last, tl!(label)).clicked() {
            list.by_last_name = last;
            ui.close();
        }
    }
}

/// Columns to tick (Outlook's Field Chooser), for the header's right-click and the ribbon.
pub fn column_menu(ui: &mut Ui, list: &mut ListSettings) {
    for c in Column::ALL {
        let mut on = list.columns.contains(&c);
        if ui.checkbox(&mut on, tl!(c.label())).changed() {
            if on {
                // In the order the menu lists them.
                list.columns.push(c);
                list.columns.sort_by_key(|x| Column::ALL.iter().position(|y| y == x));
            } else {
                list.columns.retain(|x| *x != c);
                if list.sort == Some(c) {
                    list.sort = None;
                }
            }
        }
    }
}

/// The List view's order: the people shown, sorted by the column picked. Made again when they
/// are, or the column, its direction or the language (a column's words) changed.
fn phone_order(s: &Session, st: &mut UiState) -> Arc<[At]> {
    let people = shown(s, st);
    let lang = crate::i18n::current().code();
    let list = &st.people_list;
    let fresh = |k: &(PeopleKey, Option<Column>, bool, &str)| {
        k.0.0 == s.pim_revision
            && k.0.1 == st.people_query
            && k.0.2 == st.people_book
            && k.0.3 == list.by_last_name
            && k.1 == list.sort
            && k.2 == list.descending
            && k.3 == lang
    };
    if let Some((k, order)) = &st.shown.phone
        && fresh(k)
    {
        return order.clone();
    }
    let mut ps: Vec<mailcraft_engine::Person<'_>> = people.at.iter().filter_map(|at| shown::person(s, at)).collect();
    if let Some(col) = list.sort {
        ps.sort_by_cached_key(|p| (col.text(s, p).to_lowercase(), p.card.display().to_lowercase()));
    }
    if list.descending {
        ps.reverse();
    }
    let order: Arc<[At]> = ps.iter().map(|p| (p.account.to_string(), p.at)).collect();
    let key = ((s.pim_revision, st.people_query.clone(), st.people_book.clone(), list.by_last_name), list.sort, list.descending, lang);
    st.shown.phone = Some((key, order.clone()));
    order
}

/// Everyone in a table (Outlook's List view): the name and the columns chosen (right-click the
/// header), sorted by the column clicked.
pub(super) fn phone_list(s: &Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let people = phone_order(s, st);
    let list = st.people_list.clone();
    egui::Frame::new().inner_margin(Margin::same(14)).show(ui, |ui| {
        let w = ui.available_width();
        // Column widths: the name a share and a half, the others by their weight.
        let cols: Vec<Option<Column>> = std::iter::once(None).chain(list.columns.iter().copied().map(Some)).collect();
        let weight = |c: &Option<Column>| c.map_or(1.5, Column::weight);
        let total: f32 = cols.iter().map(weight).sum::<f32>().max(1.0);
        let widths: Vec<f32> = cols.iter().map(|c| w * weight(c) / total).collect();
        // A row, filled with `fill`, or (`lit`) lit up while it's pointed at.
        let row = |ui: &mut Ui, cells: &[String], header: bool, fill: Option<egui::Color32>, lit: bool| -> (egui::Response, Vec<egui::Rect>) {
            let (r, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
            let mirror = crate::bidi::Mirror::new(r);
            if let Some(f) = if lit && resp.hovered() { Some(t.hover_row) } else { fill } {
                ui.painter().rect_filled(r, 4.0, f);
            }
            let mut x = r.left() + 8.0;
            let mut rects = Vec::new();
            for (cw, text) in widths.iter().zip(cells) {
                let font = if header { theme::semibold(crate::sizes::CAPTION) } else { theme::regular(crate::sizes::BODY) };
                let g = widgets::one_line(ui, text, font, if header { t.dim } else { t.text }, cw - 12.0);
                ui.painter().galley(egui::pos2(mirror.start(x, g.size().x), r.center().y - g.size().y / 2.0), g, t.text);
                rects.push(mirror.rect(egui::Rect::from_min_size(egui::pos2(x - 8.0, r.top()), vec2(*cw, r.height()))));
                x += cw;
            }
            (resp, rects)
        };
        // The header: click a column to sort by it (again: the other way); right-click to choose.
        let arrow = if list.descending { " ↓" } else { " ↑" };
        let heads: Vec<String> = cols
            .iter()
            .map(|c| {
                let name = c.map_or_else(|| tl!("Full name").to_string(), |c| tl!(c.label()).to_string());
                if *c == list.sort { format!("{name}{arrow}") } else { name }
            })
            .collect();
        let (head, rects) = row(ui, &heads, true, None, false);
        if head.clicked()
            && let Some(p) = head.interact_pointer_pos()
            && let Some(i) = rects.iter().position(|r| r.contains(p))
            && let Some(c) = cols.get(i)
        {
            if *c == st.people_list.sort {
                st.people_list.descending = !st.people_list.descending;
            } else {
                st.people_list.sort = *c;
                st.people_list.descending = false;
            }
        }
        let head = head.on_hover_text(tl!("Click a column to sort by it; right-click to choose the columns"));
        crate::menus::right_click(&head, |ui| column_menu(ui, &mut st.people_list));
        let line = ui.available_rect_before_wrap();
        ui.painter().line_segment([line.left_top(), line.right_top()], egui::Stroke::new(1.0, t.border));
        ui.add_space(2.0);
        if people.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(tl!("No contacts yet.")).color(t.faint));
        }
        egui::ScrollArea::vertical().auto_shrink(false).id_salt("people-phone").show_viewport(ui, |ui, viewport| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // Only the rows in view are laid out, each where it would be with all of them.
            shown::rows(
                ui,
                viewport,
                people.len(),
                |k| k as f32 * 30.0,
                None,
                |ui, i| {
                    let Some(p) = people.get(i).and_then(|at| shown::person(s, at)) else {
                        ui.allocate_exact_size(vec2(w, 30.0), Sense::hover());
                        return;
                    };
                    let c = &p.card;
                    let cells: Vec<String> = cols.iter().map(|col| col.map_or_else(|| c.display(), |col| col.text(s, &p))).collect();
                    let selected = st.person.as_deref() == Some(c.uid.as_str());
                    let id = ui.scope_id().with(("phone-row", i));
                    // Picked, it stays so under the pointer; else every other row is shaded.
                    let fill = if selected {
                        Some(t.accent_soft)
                    } else if i % 2 == 1 {
                        Some(t.chrome)
                    } else {
                        None
                    };
                    let resp = ui.push_id(id, |ui| row(ui, &cells, false, fill, !selected).0).inner;
                    if resp.clicked() {
                        st.person = Some(c.uid.clone());
                    }
                    if resp.double_clicked() && !s.person_read_only(&c.uid) {
                        acts.push(Action::Dialog(Dialog::edit_contact(c)));
                    }
                },
            );
        });
    });
}
