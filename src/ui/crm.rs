//! Interactive CRM layout preview. These are disposable test records, not
//! WhatsApp contacts or a persistent customer database.

use egui::{Frame, Margin, RichText, ScrollArea, Stroke, TextEdit, Ui};

use crate::app::App;
use crate::i18n::Locale;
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

#[derive(Debug)]
struct Lead {
    name: String,
    notes: String,
    stage: Stage,
}

/// View-only state owned by the active account and dropped with it. Never
/// serialised or sent to the backend. Only for fictitious test data.
#[derive(Default)]
pub(crate) struct Preview {
    leads: Vec<Lead>,
    search: String,
    creating: bool,
    name: String,
    notes: String,
    selected: Option<usize>,
}

impl Preview {
    fn add(&mut self) -> bool {
        let name = self.name.trim();
        if name.is_empty() {
            return false;
        }
        self.leads.push(Lead {
            name: name.to_owned(),
            notes: self.notes.trim().to_owned(),
            stage: Stage::New,
        });
        self.selected = Some(self.leads.len() - 1);
        self.name.clear();
        self.notes.clear();
        self.creating = false;
        true
    }

    fn count(&self, stage: Stage) -> usize {
        self.leads.iter().filter(|lead| lead.stage == stage).count()
    }

    fn visible(&self, lead: &Lead) -> bool {
        let query = self.search.trim().to_lowercase();
        query.is_empty()
            || lead.name.to_lowercase().contains(&query)
            || lead.notes.to_lowercase().contains(&query)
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
    ScrollArea::vertical()
        .id_salt("crm-preview")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::new().inner_margin(Margin::same(16)).show(ui, |ui| {
                board(ui, &mut app.crm_preview, locale, &palette);
            });
        });
}

fn board(ui: &mut Ui, preview: &mut Preview, locale: Locale, palette: &Palette) {
    ui.heading(tr(locale, "CRM · Leads", "CRM · Leads"));
    ui.label(
        RichText::new(tr(
            locale,
            "Interactive preview. Use fictitious data only: records are lost when the app closes. No WhatsApp data is accessed.",
            "Prévia interativa. Use apenas dados fictícios: os registros são apagados ao fechar o aplicativo. Nenhum dado do WhatsApp é acessado.",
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
        if ui
            .button(tr(locale, "+ Test lead", "+ Lead de teste"))
            .clicked()
        {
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
                ui.strong(tr(locale, "New test lead", "Novo lead de teste"));
                ui.label(tr(locale, "Fictitious name", "Nome fictício"));
                ui.add(TextEdit::singleline(&mut preview.name).desired_width(260.0));
                ui.label(tr(locale, "Test notes", "Observações de teste"));
                ui.add(TextEdit::multiline(&mut preview.notes).desired_rows(2));
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            !preview.name.trim().is_empty(),
                            egui::Button::new(tr(locale, "Add", "Adicionar")),
                        )
                        .clicked()
                    {
                        preview.add();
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
    if let Some(index) = preview.selected
        && let Some(lead) = preview.leads.get_mut(index)
    {
        ui.add_space(12.0);
        Frame::new()
            .inner_margin(Margin::same(12))
            .stroke(Stroke::new(1.0, palette.outline))
            .corner_radius(8)
            .show(ui, |ui| {
                ui.strong(tr(locale, "Lead details", "Detalhes do lead"));
                ui.label(&lead.name);
                ui.label(tr(locale, "Notes", "Observações"));
                ui.add(TextEdit::multiline(&mut lead.notes).desired_rows(3));
                ui.label(tr(locale, "Stage", "Etapa"));
                ui.horizontal_wrapped(|ui| {
                    for stage in Stage::ALL {
                        ui.selectable_value(&mut lead.stage, stage, stage.label(locale));
                    }
                });
            });
        if ui
            .button(tr(locale, "Close details", "Fechar detalhes"))
            .clicked()
        {
            preview.selected = None;
        }
    }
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
                for (index, lead) in preview.leads.iter().enumerate() {
                    if lead.stage != stage || !preview.visible(lead) {
                        continue;
                    }
                    any = true;
                    ui.push_id(index, |ui| {
                        if ui
                            .selectable_label(selected == Some(index), &lead.name)
                            .clicked()
                        {
                            selected = Some(index);
                        }
                    });
                }
                preview.selected = selected;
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

    #[test]
    fn empty_name_is_rejected_and_new_records_start_at_new() {
        let mut preview = Preview {
            name: "  ".into(),
            ..Preview::default()
        };
        assert!(!preview.add());
        preview.name = "  Example  ".into();
        assert!(preview.add());
        assert_eq!(preview.leads[0].name, "Example");
        assert_eq!(preview.count(Stage::New), 1);
        assert_eq!(preview.selected, Some(0));
        assert!(preview.name.is_empty());
    }

    #[test]
    fn search_and_stage_counts_follow_changes() {
        let mut preview = Preview {
            name: "Test Lead".into(),
            notes: "Sample notes".into(),
            ..Preview::default()
        };
        assert!(preview.add());
        preview.search = "SAMPLE".into();
        assert!(preview.visible(&preview.leads[0]));
        preview.search = "missing".into();
        assert!(!preview.visible(&preview.leads[0]));
        preview.leads[0].stage = Stage::Won;
        assert_eq!(preview.count(Stage::New), 0);
        assert_eq!(preview.count(Stage::Won), 1);
        assert!(Preview::default().leads.is_empty());
    }
}
