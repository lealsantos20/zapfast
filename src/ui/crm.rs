//! Account-local CRM view. The worker alone opens and modifies encrypted storage.

use egui::{Frame, Margin, RichText, ScrollArea, Stroke, TextEdit, Ui};

use crate::app::App;
use crate::archive::crm::{Change, Lead, Operation, Request, Response};
use crate::i18n::Locale;
use crate::model::{Action, Chat, ChatKind, Page, phone_of};
use crate::theme::Icon;
use crate::theme::Palette;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Stage {
    #[default]
    New,
    Contact,
    Negotiation,
    Won,
    Lost,
}

impl Stage {
    const ALL: [Self; 5] = [
        Self::New,
        Self::Contact,
        Self::Negotiation,
        Self::Won,
        Self::Lost,
    ];

    fn label(self, locale: Locale) -> &'static str {
        match self {
            Self::New => tr(locale, "New", "Novos"),
            Self::Contact => tr(locale, "In contact", "Em contato"),
            Self::Negotiation => tr(locale, "Negotiation", "Negociação"),
            Self::Won => tr(locale, "Won", "Ganhos"),
            Self::Lost => tr(locale, "Lost", "Perdidos"),
        }
    }
}

// Fork-only UI copy; otherwise use English as a fallback.
fn tr(locale: Locale, en: &'static str, pt: &'static str) -> &'static str {
    if matches!(
        locale,
        Locale::PortugueseBrazil | Locale::PortuguesePortugal
    ) {
        pt
    } else {
        en
    }
}

/// Draft fields and the last confirmed snapshot, owned by one account.
#[derive(Default)]
pub(crate) struct Preview {
    owner: Option<String>,
    next_token: u64,
    pending: Option<u64>,
    loaded: bool,
    failed: bool,
    leads: Vec<Lead>,
    search: String,
    creating: bool,
    name: String,
    notes: String,
    selected: Option<i64>,
    confirm_delete: bool,
    edit_name: String,
    edit_notes: String,
    edit_stage: Stage,
}

impl Preview {
    pub(crate) fn set_owner(&mut self, owner: Option<String>) {
        if self.owner != owner {
            // Tokens never restart on unlink or reconnect: ignore old replies
            // even when the same phone returns.
            *self = Self {
                owner,
                next_token: self.next_token,
                ..Self::default()
            };
        }
    }

    fn request(&mut self, operation: Operation) -> Option<Request> {
        if self.pending.is_some() {
            return None;
        }
        let owner = self.owner.clone()?;
        self.next_token = self.next_token.wrapping_add(1);
        self.pending = Some(self.next_token);
        self.failed = false;
        Some(Request {
            owner,
            token: self.next_token,
            operation,
        })
    }

    fn add(&mut self) -> Option<Request> {
        let name = self.name.trim().to_owned();
        if !self.loaded || name.is_empty() {
            return None;
        }
        self.request(Operation::Add {
            name,
            notes: self.notes.trim().to_owned(),
        })
    }

    fn save(&mut self) -> Option<Request> {
        if !self.loaded || self.edit_name.trim().is_empty() {
            return None;
        }
        self.request(Operation::Update {
            id: self.selected?,
            name: self.edit_name.trim().to_owned(),
            notes: self.edit_notes.clone(),
            stage: self.edit_stage as i64,
        })
    }

    fn select(&mut self, id: i64) {
        if let Some(lead) = self.leads.iter().find(|lead| lead.id == id) {
            self.selected = Some(id);
            self.confirm_delete = false;
            self.edit_name.clone_from(&lead.name);
            self.edit_notes.clone_from(&lead.notes);
            self.edit_stage = Stage::ALL
                .get(lead.stage as usize)
                .copied()
                .unwrap_or_default();
        }
    }

    pub(crate) fn receive(&mut self, response: Response) {
        if self.owner.as_deref() != Some(response.owner.as_str())
            || self.pending != Some(response.token)
        {
            return;
        }
        self.pending = None;
        match response.result {
            Ok(Change::Loaded(leads)) => {
                self.leads = leads;
                self.loaded = true;
            }
            Ok(Change::Deleted { id }) => {
                self.leads.retain(|lead| lead.id != id);
                if self.selected == Some(id) {
                    self.selected = None;
                    self.confirm_delete = false;
                }
            }
            Ok(Change::Added(lead)) => {
                let id = lead.id;
                if let Some(existing) = self.leads.iter_mut().find(|existing| existing.id == id) {
                    *existing = lead;
                } else {
                    self.leads.push(lead);
                }
                self.select(id);
                self.name.clear();
                self.notes.clear();
                self.creating = false;
            }
            Ok(Change::Updated {
                id,
                name,
                notes,
                stage,
            }) => {
                if let Some(lead) = self.leads.iter_mut().find(|lead| lead.id == id) {
                    lead.name = name;
                    lead.notes = notes;
                    lead.stage = stage;
                }
            }
            Err(()) => self.failed = true,
        }
    }

    fn count(&self, stage: Stage) -> usize {
        self.leads
            .iter()
            .filter(|lead| lead.stage == stage as i64)
            .count()
    }

    fn visible(&self, lead: &Lead) -> bool {
        let query = self.search.trim().to_lowercase();
        query.is_empty()
            || lead.name.to_lowercase().contains(&query)
            || lead.notes.to_lowercase().contains(&query)
    }
}

fn owner(app: &App) -> Option<String> {
    if app.is_connected() && !app.backend.is_offline() {
        app.me
            .as_deref()
            .and_then(phone_of)
            .filter(|phone| !phone.is_empty())
            .map(str::to_owned)
    } else {
        None
    }
}

fn linkable(chat: &Chat) -> bool {
    !chat.locked
        && chat.kind == ChatKind::Direct
        && chat.id.split_once('@').is_some_and(|(user, server)| {
            !user.is_empty() && matches!(server, "s.whatsapp.net" | "lid")
        })
}

pub(crate) fn chat_menu(app: &mut App, ui: &mut fastframe_ui::MenuUi<'_>, chat: &Chat) {
    if !linkable(chat) {
        return;
    }
    let owner = owner(app);
    app.crm_preview.set_owner(owner);
    let locale = app.locale;
    let preview = &mut app.crm_preview;
    if preview.owner.is_none() {
        return;
    }
    if !preview.loaded {
        if !preview.failed {
            if let Some(request) = preview.request(Operation::Load) {
                app.actions.push(Action::Crm(request));
            }
            super::menu::item_enabled(
                ui,
                Some(Icon::Check),
                tr(locale, "Loading CRM…", "Carregando CRM…"),
                false,
            );
        } else if super::menu::item(
            ui,
            Some(Icon::Check),
            tr(locale, "Retry CRM", "Tentar CRM novamente"),
        ) && let Some(request) = preview.request(Operation::Load)
        {
            app.actions.push(Action::Crm(request));
        }
        return;
    }
    let linked = preview
        .leads
        .iter()
        .find(|lead| lead.chat_id.as_deref() == Some(chat.id.as_str()))
        .map(|lead| lead.id);
    let label = if linked.is_some() {
        tr(locale, "Open lead in CRM", "Abrir lead no CRM")
    } else {
        tr(locale, "Add to CRM", "Adicionar ao CRM")
    };
    if super::menu::item_enabled(ui, Some(Icon::Check), label, preview.pending.is_none()) {
        if let Some(id) = linked {
            preview.select(id);
        } else {
            let name = app.chat_title(chat);
            if let Some(request) = app.crm_preview.request(Operation::AddLinked {
                name: if name.trim().is_empty() {
                    chat.id.clone()
                } else {
                    name
                },
                chat_id: chat.id.clone(),
            }) {
                app.actions.push(Action::Crm(request));
            }
        }
        app.actions.push(Action::Open(Page::Crm));
    }
}

pub(crate) fn show(app: &mut App, ui: &mut Ui) {
    let locale = app.locale;
    let palette = app.palette;
    if super::narrow(ui.ctx())
        && ui
            .button(tr(locale, "Back to chats", "Voltar às conversas"))
            .clicked()
    {
        let actions = super::rail::Destination::Chats.actions(app);
        app.actions.extend(actions);
    }

    let owner = owner(app);
    app.crm_preview.set_owner(owner);
    let mut request = None;
    let mut open_chat = None;
    let available = app
        .crm_preview
        .selected
        .and_then(|id| app.crm_preview.leads.iter().find(|lead| lead.id == id))
        .and_then(|lead| lead.chat_id.as_deref())
        .and_then(|id| app.chat(id))
        .filter(|chat| linkable(chat))
        .map(|chat| chat.id.clone());
    ScrollArea::vertical()
        .id_salt("crm-preview")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                let preview = &mut app.crm_preview;
                ui.heading(tr(locale, "CRM · Leads", "CRM · Leads"));
                if preview.owner.is_none() {
                    ui.label(tr(
                        locale,
                        "Connect your WhatsApp account to open the CRM.",
                        "Conecte sua conta do WhatsApp para abrir o CRM.",
                    ));
                    return;
                }
                if preview.failed {
                    ui.label(tr(
                        locale,
                        "Could not access the CRM. Check the system keyring or retry. Your data has not been reset.",
                        "Não foi possível acessar o CRM. Verifique o cofre de senhas do sistema ou tente novamente. Seus dados não foram apagados.",
                    ));
                }
                if !preview.loaded {
                    if !preview.failed
                        || ui.button(tr(locale, "Retry", "Tentar novamente")).clicked()
                    {
                        request = preview.request(Operation::Load);
                    }
                    if preview.pending.is_some() {
                        ui.spinner();
                    }
                    return;
                }
                if preview.pending.is_some() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(tr(locale, "Saving…", "Salvando…"));
                    });
                }
                ui.scope(|ui| {
                    if preview.pending.is_some() {
                        ui.disable();
                    }
                    request = board(ui, preview, locale, &palette, &available, &mut open_chat);
                });
            });
        });
    if let Some(request) = request {
        app.actions.push(Action::Crm(request));
    }
    if let Some(chat) = open_chat {
        app.actions.push(Action::Open(Page::Chats));
        app.actions.push(Action::OpenChat(chat));
    }
}

fn board(
    ui: &mut Ui,
    preview: &mut Preview,
    locale: Locale,
    palette: &Palette,
    available: &Option<String>,
    open_chat: &mut Option<String>,
) -> Option<Request> {
    let mut request = None;
    ui.label(
        RichText::new(tr(
            locale,
            "Manually entered leads, encrypted on this device.",
            "Leads cadastrados manualmente, criptografados neste dispositivo.",
        ))
        .color(palette.secondary),
    );
    ui.add_space(12.0);

    let total = preview.leads.len();
    let won = preview.count(Stage::Won);
    let lost = preview.count(Stage::Lost);
    ui.horizontal_wrapped(|ui| {
        metric(ui, palette, tr(locale, "Total", "Total"), total);
        metric(
            ui,
            palette,
            tr(locale, "Open", "Em aberto"),
            total - won - lost,
        );
        metric(ui, palette, tr(locale, "Won", "Ganhos"), won);
        metric(ui, palette, tr(locale, "Lost", "Perdidos"), lost);
    });
    ui.add_space(12.0);
    ui.horizontal_wrapped(|ui| {
        ui.add(
            TextEdit::singleline(&mut preview.search)
                .desired_width(220.0)
                .hint_text(tr(locale, "Search leads", "Pesquisar leads")),
        );
        if ui.button(tr(locale, "+ Lead", "+ Lead")).clicked() {
            preview.creating = true;
        }
    });

    if preview.creating {
        ui.add_space(8.0);
        Frame::new()
            .inner_margin(Margin::same(12))
            .stroke(Stroke::new(1.0, palette.outline))
            .corner_radius(8)
            .show(ui, |ui| {
                ui.strong(tr(locale, "New lead", "Novo lead"));
                ui.label(tr(locale, "Name", "Nome"));
                ui.add(TextEdit::singleline(&mut preview.name).desired_width(260.0));
                ui.label(tr(locale, "Notes", "Observações"));
                ui.add(TextEdit::multiline(&mut preview.notes).desired_rows(2));
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !preview.name.trim().is_empty(),
                            egui::Button::new(tr(locale, "Add", "Adicionar")),
                        )
                        .clicked()
                    {
                        request = preview.add();
                    }
                    if ui.button(tr(locale, "Cancel", "Cancelar")).clicked() {
                        preview.creating = false;
                        preview.name.clear();
                        preview.notes.clear();
                    }
                });
            });
    }
    ui.add_space(12.0);
    ui.strong(tr(locale, "Pipeline", "Funil de vendas"));

    if ui.available_width() >= 920.0 {
        ui.columns(Stage::ALL.len(), |columns| {
            for (ui, stage) in columns.iter_mut().zip(Stage::ALL) {
                column(ui, preview, locale, palette, stage);
            }
        });
    } else {
        // Do not squeeze cards or their labels at higher zoom or narrow widths.
        for stage in Stage::ALL {
            column(ui, preview, locale, palette, stage);
        }
    }
    if let Some(id) = preview.selected
        && let Some(lead) = preview.leads.iter().find(|lead| lead.id == id)
    {
        let chat_id = lead.chat_id.clone();
        ui.add_space(12.0);
        Frame::new()
            .inner_margin(Margin::same(12))
            .stroke(Stroke::new(1.0, palette.outline))
            .corner_radius(8)
            .show(ui, |ui| {
                ui.strong(tr(locale, "Lead details", "Detalhes do lead"));
                ui.label(tr(locale, "Name", "Nome"));
                ui.add(TextEdit::singleline(&mut preview.edit_name).desired_width(260.0));
                if let Some(id) = chat_id.as_ref()
                    && available.as_ref() == Some(id)
                    && ui
                        .button(tr(
                            locale,
                            "Open WhatsApp chat",
                            "Abrir conversa no WhatsApp",
                        ))
                        .clicked()
                {
                    *open_chat = Some(id.clone());
                }
                ui.label(tr(locale, "Notes", "Observações"));
                ui.add(TextEdit::multiline(&mut preview.edit_notes).desired_rows(3));
                ui.label(tr(locale, "Stage", "Etapa"));
                ui.horizontal_wrapped(|ui| {
                    for stage in Stage::ALL {
                        ui.selectable_value(&mut preview.edit_stage, stage, stage.label(locale));
                    }
                });
                if ui
                    .add_enabled(
                        !preview.edit_name.trim().is_empty(),
                        egui::Button::new(tr(locale, "Save changes", "Salvar alterações")),
                    )
                    .clicked()
                    && request.is_none()
                {
                    request = preview.save();
                }
                if preview.confirm_delete {
                    ui.label(tr(
                        locale,
                        "Delete this lead? The WhatsApp chat will be kept.",
                        "Excluir este lead? A conversa do WhatsApp será mantida.",
                    ));
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .button(tr(locale, "Confirm deletion", "Confirmar exclusão"))
                            .clicked()
                        {
                            request = preview.request(Operation::Delete { id });
                        }
                        if ui.button(tr(locale, "Cancel", "Cancelar")).clicked() {
                            preview.confirm_delete = false;
                        }
                    });
                } else if ui
                    .button(tr(locale, "Delete lead", "Excluir lead"))
                    .clicked()
                {
                    preview.confirm_delete = true;
                }
            });
        if ui
            .button(tr(locale, "Close details", "Fechar detalhes"))
            .clicked()
        {
            preview.selected = None;
            preview.confirm_delete = false;
        }
    }
    request
}

fn metric(ui: &mut Ui, palette: &Palette, label: &str, count: usize) {
    Frame::new()
        .fill(palette.surface_hover)
        .corner_radius(8)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_width(100.0);
            ui.label(RichText::new(label).color(palette.secondary));
            ui.label(RichText::new(count.to_string()).size(24.0).strong());
        });
}

fn column(ui: &mut Ui, preview: &mut Preview, locale: Locale, palette: &Palette, stage: Stage) {
    ui.push_id(stage as u8, |ui| {
        Frame::new()
            .stroke(Stroke::new(1.0, palette.outline))
            .corner_radius(8)
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.strong(format!(
                    "{} · {}",
                    stage.label(locale),
                    preview.count(stage)
                ));
                ui.separator();
                let mut any = false;
                let mut selected = preview.selected;
                for lead in &preview.leads {
                    if lead.stage != stage as i64 || !preview.visible(lead) {
                        continue;
                    }
                    any = true;
                    ui.push_id(lead.id, |ui| {
                        if ui
                            .selectable_label(selected == Some(lead.id), &lead.name)
                            .clicked()
                        {
                            selected = Some(lead.id);
                        }
                    });
                }
                if selected != preview.selected
                    && let Some(id) = selected
                {
                    preview.select(id);
                }
                if !any {
                    ui.label(
                        RichText::new(tr(locale, "No matching leads", "Nenhum lead encontrado"))
                            .color(palette.secondary),
                    );
                }
            });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ready() -> Preview {
        let mut preview = Preview::default();
        preview.set_owner(Some("111".into()));
        let request = preview.request(Operation::Load).unwrap();
        preview.receive(Response {
            owner: request.owner,
            token: request.token,
            result: Ok(Change::Loaded(Vec::new())),
        });
        preview
    }

    #[test]
    fn new_record_appears_only_after_persisted_reply() {
        let mut preview = ready();
        preview.name = "  ".into();
        assert!(preview.add().is_none());
        preview.name = "  Example  ".into();
        let request = preview.add().unwrap();
        assert!(preview.leads.is_empty());
        assert!(preview.add().is_none());
        preview.receive(Response {
            owner: request.owner,
            token: request.token,
            result: Ok(Change::Added(Lead {
                id: 42,
                name: "Example".into(),
                notes: "Sample notes".into(),
                stage: 0,
                chat_id: None,
            })),
        });
        assert_eq!(preview.count(Stage::New), 1);
        assert_eq!(preview.selected, Some(42));
        assert!(preview.name.is_empty());
        preview.search = "SAMPLE".into();
        assert!(preview.visible(&preview.leads[0]));
        preview.search = "missing".into();
        assert!(!preview.visible(&preview.leads[0]));
        preview.edit_name = " Renamed ".into();
        preview.edit_stage = Stage::Won;
        let request = preview.save().unwrap();
        assert_eq!(preview.count(Stage::New), 1);
        preview.receive(Response {
            owner: request.owner,
            token: request.token,
            result: Ok(Change::Updated {
                id: 42,
                name: "Renamed".into(),
                notes: "Sample notes".into(),
                stage: 3,
            }),
        });
        assert_eq!(preview.count(Stage::Won), 1);
        assert_eq!(preview.leads[0].name, "Renamed");
    }

    #[test]
    fn deletion_updates_the_board_only_after_confirmation_from_storage() {
        let mut preview = ready();
        preview.leads.push(Lead {
            id: 42,
            name: "Example".into(),
            notes: String::new(),
            stage: 0,
            chat_id: Some("fixture@s.whatsapp.net".into()),
        });
        preview.select(42);
        preview.confirm_delete = true;
        let request = preview.request(Operation::Delete { id: 42 }).unwrap();
        assert_eq!(preview.leads.len(), 1);
        preview.receive(Response {
            owner: request.owner,
            token: request.token,
            result: Ok(Change::Deleted { id: 42 }),
        });
        assert!(preview.leads.is_empty());
        assert_eq!(preview.selected, None);
        assert!(!preview.confirm_delete);
    }

    #[test]
    fn failure_preserves_draft_and_relink_rejects_late_reply() {
        let mut preview = ready();
        preview.name = "Example".into();
        let request = preview.add().unwrap();
        preview.receive(Response {
            owner: request.owner,
            token: request.token,
            result: Err(()),
        });
        assert_eq!(preview.name, "Example");
        assert!(preview.leads.is_empty());
        let late = preview.add().unwrap();
        preview.set_owner(None);
        preview.set_owner(Some("111".into()));
        let fresh = preview.request(Operation::Load).unwrap();
        preview.receive(Response {
            owner: late.owner,
            token: late.token,
            result: Ok(Change::Added(Lead {
                id: 42,
                name: "Old result".into(),
                notes: String::new(),
                stage: 0,
                chat_id: None,
            })),
        });
        assert!(preview.leads.is_empty());
        assert_eq!(preview.pending, Some(fresh.token));
        assert!(preview.name.is_empty());
    }
}
