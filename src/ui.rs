use gpui::{
    Context, Div, FontWeight, ObjectFit, Render, SharedString, Window, div, img, prelude::*, px,
    rgba,
};

use crate::{
    app::{Action, Overlay, PickerTarget, StatusTone, Suri},
    diagnostics::CheckStatus,
    print::{
        ColorMode, Duplex, NUp, Orientation, PageSelection, Scale,
    },
    theme::Theme,
};

impl Render for Suri {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme().clone();
        div()
            .id("suri-root")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(theme.canvas())
            .text_color(theme.text())
            .on_drop(cx.listener(|this, paths: &gpui::ExternalPaths, _, cx| {
                this.drop_paths(paths.paths().to_vec(), cx);
            }))
            .on_action(cx.listener(|this, _: &crate::OpenFiles, window, cx| {
                this.action(Action::OpenFiles, window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::PasteClipboard, window, cx| {
                this.action(Action::Paste, window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::PrintDocument, window, cx| {
                this.action(Action::Print, window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::RefreshPrinter, window, cx| {
                this.action(Action::RefreshPrinter, window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::ShowDiagnostics, window, cx| {
                this.action(Action::ShowDiagnostics, window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::ShowScan, window, cx| {
                this.action(Action::ShowScan, window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::ShowThemes, window, cx| {
                this.action(Action::ShowThemes, window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::NextPage, window, cx| {
                this.action(Action::SelectPage(this.page_after(1)), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::PreviousPage, window, cx| {
                this.action(Action::SelectPage(this.page_after(-1)), window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::CloseOverlay, window, cx| {
                this.action(Action::CloseOverlay, window, cx);
            }))
            .on_action(cx.listener(|this, _: &crate::QuitSuri, window, cx| {
                this.action(Action::Quit, window, cx);
            }))
            .child(self.top_bar(&theme, cx))
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.0))
                    .flex()
                    .child(self.sidebar(&theme, cx))
                    .child(self.workspace(&theme, cx))
                    .child(self.settings_panel(&theme, cx)),
            )
            .child(self.status_bar(&theme))
            .children(self.overlay_layer(&theme, cx))
    }
}

impl Suri {
    fn click(
        &self,
        action: Action,
        cx: &mut Context<Self>,
    ) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static {
        cx.listener(move |this, _, window, cx| this.action(action.clone(), window, cx))
    }

    fn page_after(&self, delta: i32) -> usize {
        let count = self
            .active_document()
            .map(|document| document.page_count())
            .unwrap_or(1);
        let page = self.preview.page as i32 + delta;
        page.clamp(0, count.saturating_sub(1) as i32) as usize
    }

    fn top_bar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let title = self
            .active_document()
            .map(|document| document.title.clone())
            .unwrap_or_else(|| "Native printing atelier".to_string());
        let subtitle = self
            .active_document()
            .map(|document| {
                format!(
                    "{} · {} {}",
                    document.kind.label(),
                    document.page_count(),
                    if document.page_count() == 1 {
                        "page"
                    } else {
                        "pages"
                    }
                )
            })
            .unwrap_or_else(|| "Drop a file, paste, or open a document".to_string());

        div()
            .flex_none()
            .h(px(64.0))
            .px_5()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(theme.border())
            .bg(theme.surface())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .size(px(38.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(theme.radius_medium()))
                            .bg(theme.accent())
                            .text_color(theme.accent_text())
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("刷"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_lg()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child("Suri"),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.faint())
                                            .child("刷り · printing atelier"),
                                    ),
                            )
                            .child(
                                div()
                                    .max_w(px(520.0))
                                    .truncate()
                                    .text_sm()
                                    .text_color(theme.muted())
                                    .child(format!("{title}   {subtitle}")),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        self.button(theme, "open", "Open", ButtonKind::Ghost, cx)
                            .on_click(self.click(Action::OpenFiles, cx)),
                    )
                    .child(
                        self.button(theme, "paste", "Paste", ButtonKind::Ghost, cx)
                            .on_click(self.click(Action::Paste, cx)),
                    )
                    .child(
                        self.button(
                            theme,
                            "theme",
                            format!("Theme · {}", self.theme().name),
                            ButtonKind::Ghost,
                            cx,
                        )
                        .on_click(self.click(Action::ShowThemes, cx)),
                    )
                    .child(
                        self.button(theme, "scan", "Scan", ButtonKind::Ghost, cx)
                            .on_click(self.click(Action::ShowScan, cx)),
                    )
                    .child(
                        self.button(theme, "diagnostics", "Diagnostics", ButtonKind::Ghost, cx)
                            .on_click(self.click(Action::ShowDiagnostics, cx)),
                    )
                    .child(
                        self.button(
                            theme,
                            "print",
                            if self.printing { "Printing…" } else { "Print" },
                            ButtonKind::Primary,
                            cx,
                        )
                        .when(!self.printing && self.active_document().is_some(), |button| {
                            button.on_click(self.click(Action::Print, cx))
                        }),
                    ),
            )
    }

    fn sidebar(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        div()
            .flex_none()
            .w(px(286.0))
            .h_full()
            .flex()
            .flex_col()
            .border_r_1()
            .border_color(theme.border())
            .bg(theme.surface())
            .child(self.documents_section(theme, cx))
            .child(self.printers_section(theme, cx))
    }

    fn documents_section(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().gap_1().px_2();
        if self.documents.is_empty() {
            list = list.child(
                div()
                    .mt_1()
                    .p_4()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .rounded(px(theme.radius_medium()))
                    .border_1()
                    .border_dashed()
                    .border_color(theme.border())
                    .bg(theme.canvas())
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child("Drop files here"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted())
                            .text_center()
                            .child("PDF · images · CBZ"),
                    ),
            );
        } else {
            for (index, open) in self.documents.iter().enumerate() {
                let selected = self.active == Some(index);
                let document = &open.document;
                let thumbnail = self
                    .thumbnails
                    .get(&(document.id, 0))
                    .map(|image| img(image.clone()).size_full().object_fit(ObjectFit::Cover));
                let has_thumbnail = thumbnail.is_some();
                let row = div()
                    .id(("document", index))
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_1p5()
                    .rounded(px(theme.radius_small()))
                    .cursor_pointer()
                    .when(selected, |row| row.bg(theme.selection()))
                    .hover(|row| row.bg(theme.raised()))
                    .on_click(self.click(Action::SelectDocument(index), cx))
                    .child(
                        div()
                            .flex_none()
                            .size(px(40.0))
                            .overflow_hidden()
                            .rounded(px(theme.radius_small()))
                            .bg(theme.raised())
                            .border_1()
                            .border_color(theme.border())
                            .when_some(thumbnail, |card, image| card.child(image))
                            .when(!has_thumbnail, |card| {
                                card.flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(theme.faint())
                                    .child(format!("{}", index + 1))
                            }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(document.title.clone()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(theme.muted())
                                    .child(format!(
                                        "{} · {} p",
                                        document.kind.label(),
                                        document.page_count()
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id(("remove-document", index))
                            .flex_none()
                            .size(px(22.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(theme.radius_small()))
                            .text_sm()
                            .text_color(theme.faint())
                            .cursor_pointer()
                            .hover(|button| {
                                button.bg(theme.raised()).text_color(theme.danger())
                            })
                            .on_click(self.click(Action::RemoveDocument(index), cx))
                            .child("×"),
                    );
                list = list.child(row);
            }
        }

        div()
            .flex_none()
            .flex()
            .flex_col()
            .pt_4()
            .pb_2()
            .child(section_header(theme, "Documents", Some(self.documents.len())))
            .child(
                div()
                    .id("document-list")
                    .max_h(px(270.0))
                    .overflow_y_scroll()
                    .child(list),
            )
    }

    fn printers_section(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut content = div().flex().flex_col().gap_2().px_2();
        if self.printers.is_empty() {
            content = content.child(
                div()
                    .p_3()
                    .rounded(px(theme.radius_medium()))
                    .border_1()
                    .border_color(theme.border())
                    .bg(theme.canvas())
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child(if self.loading_printers {
                                "Looking for printers…"
                            } else {
                                "No CUPS queues"
                            }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted())
                            .child("Add a printer with CUPS, then refresh this list."),
                    )
                    .child(
                        self.button(theme, "refresh-empty", "Refresh", ButtonKind::Secondary, cx)
                            .on_click(self.click(Action::RefreshPrinter, cx)),
                    ),
            );
        } else {
            for (index, printer) in self.printers.iter().enumerate() {
                let selected = index == self.selected_printer;
                let dot = match printer.state {
                    crate::print::PrinterState::Idle => theme.success(),
                    crate::print::PrinterState::Processing => theme.warning(),
                    crate::print::PrinterState::Stopped => theme.danger(),
                    crate::print::PrinterState::Unknown => theme.faint(),
                };
                let row = div()
                    .id(("printer", index))
                    .p_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(theme.radius_small()))
                    .border_1()
                    .border_color(if selected {
                        theme.accent_soft(0.45)
                    } else {
                        theme.border()
                    })
                    .bg(if selected { theme.raised() } else { theme.canvas() })
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.raised()))
                    .on_click(self.click(Action::SelectPrinter(index), cx))
                    .child(div().flex_none().size(px(7.0)).rounded_full().bg(dot))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.0))
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .truncate()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(printer.display_name().to_string()),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .text_xs()
                                    .text_color(theme.muted())
                                    .child(format!(
                                        "{} · {}",
                                        printer.state.label(),
                                        printer.connection()
                                    )),
                            ),
                    );
                content = content.child(row);
            }
        }

        if let Some(printer) = self.selected_printer() {
            content = content.child(
                div()
                    .mt_1()
                    .p_2p5()
                    .rounded(px(theme.radius_medium()))
                    .border_1()
                    .border_color(theme.border())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted())
                            .child(printer.status_detail()),
                    )
                    .when(!printer.make_model.is_empty(), |card| {
                        card.child(
                            div()
                                .text_xs()
                                .text_color(theme.faint())
                                .child(printer.make_model.clone()),
                        )
                    })
                    .when(!printer.location.is_empty(), |card| {
                        card.child(
                            div()
                                .text_xs()
                                .text_color(theme.faint())
                                .child(printer.location.clone()),
                        )
                    })
                    .when(!self.supplies().is_empty(), |card| {
                        card.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .children(self.supplies().iter().take(6).map(|supply| {
                                    let percent = supply.percent();
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex()
                                                .justify_between()
                                                .text_xs()
                                                .child(if supply.kind.is_empty() {
                                                    supply.name.clone()
                                                } else {
                                                    format!("{} · {}", supply.name, supply.kind)
                                                })
                                                .child(
                                                    percent
                                                        .map(|value| format!("{value}%"))
                                                        .unwrap_or_else(|| "—".to_string()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .h(px(4.0))
                                                .w_full()
                                                .rounded_full()
                                                .bg(theme.raised())
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(gpui::relative(
                                                            percent.unwrap_or(0) as f32 / 100.0,
                                                        ))
                                                        .rounded_full()
                                                        .bg(if percent.unwrap_or(0) < 15 {
                                                            theme.danger()
                                                        } else {
                                                            gpui::rgb(supply.color)
                                                        }),
                                                ),
                                        )
                                })),
                        )
                    })
                    .when(!self.jobs.is_empty(), |card| {
                        card.child(
                            div()
                                .pt_2()
                                .border_t_1()
                                .border_color(theme.border())
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted())
                                        .child("Active jobs"),
                                )
                                .children(self.jobs.iter().take(4).map(|job| {
                                    div()
                                        .flex()
                                        .justify_between()
                                        .gap_2()
                                        .text_xs()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.0))
                                                .flex()
                                                .flex_col()
                                                .gap_0p5()
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .child(job.title.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .truncate()
                                                        .text_color(theme.faint())
                                                        .child(format!(
                                                            "{} · {} KB",
                                                            job.printer, job.size_kb
                                                        )),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .flex_none()
                                                .text_color(theme.faint())
                                                .child(format!("#{} {}", job.id, job.state)),
                                        )
                                })),
                        )
                    }),
            );
        }

        div()
            .flex_1()
            .min_h(px(0.0))
            .flex()
            .flex_col()
            .pt_2()
            .border_t_1()
            .border_color(theme.border())
            .child(
                div()
                    .px_4()
                    .pb_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_label(theme, "Printers"))
                    .child(
                        div()
                            .id("refresh-printers")
                            .px_2()
                            .py_1()
                            .rounded(px(theme.radius_small()))
                            .text_xs()
                            .text_color(theme.muted())
                            .cursor_pointer()
                            .hover(|button| button.bg(theme.raised()).text_color(theme.text()))
                            .on_click(self.click(Action::RefreshPrinter, cx))
                            .child("Refresh"),
                    ),
            )
            .child(
                div()
                    .id("printer-list")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(content),
            )
    }

    fn workspace(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let page = self.preview.page;
        let count = self
            .active_document()
            .map(|document| document.page_count())
            .unwrap_or(0);
        let page_size = self
            .active_document()
            .and_then(|document| document.page_meta(page))
            .map(|page| {
                format!(
                    "{:.0} × {:.0} mm",
                    page.width_pt * 25.4 / 72.0,
                    page.height_pt * 25.4 / 72.0
                )
            })
            .unwrap_or_default();

        let canvas = if let Some(document) = self.active_document() {
            let body = if let Some(error) = &self.preview.error {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .text_sm()
                    .text_color(theme.danger())
                    .child("This page could not be rendered")
                    .child(div().text_xs().text_color(theme.muted()).child(error.clone()))
            } else if let Some(image) = &self.preview.image {
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        img(image.clone())
                            .w_full()
                            .h_full()
                            .object_fit(ObjectFit::Contain),
                    )
            } else {
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.accent())
                            .child("Rendering page…"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted())
                            .child(format!(
                                "{} · page {}",
                                document.title,
                                page + 1
                            )),
                    )
            };
            div()
                .flex_1()
                .min_h(px(0.0))
                .p_5()
                .flex()
                .flex_col()
                .gap_3()
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted())
                                        .child("PREVIEW"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.faint())
                                        .child(format!(
                                            "{} / {}",
                                            page + 1,
                                            document.page_count()
                                        )),
                                )
                                .when(!page_size.is_empty(), |row| {
                                    row.child(
                                        div()
                                            .text_xs()
                                            .text_color(theme.faint())
                                            .child(page_size.clone()),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .child(
                                    nav_button(theme, "prev-page", "‹", page > 0)
                                        .on_click(self.click(
                                            Action::SelectPage(page.saturating_sub(1)),
                                            cx,
                                        )),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted())
                                        .child(format!("Page {} of {}", page + 1, count)),
                                )
                                .child(
                                    nav_button(theme, "next-page", "›", page + 1 < count)
                                        .on_click(self.click(
                                            Action::SelectPage((page + 1).min(count.saturating_sub(1))),
                                            cx,
                                        )),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h(px(0.0))
                        .w_full()
                        .rounded(px(theme.radius_large()))
                        .border_1()
                        .border_color(theme.border())
                        .bg(theme.backdrop())
                        .p_4()
                        .child(
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(body),
                        ),
                )
                .child(self.thumbnail_strip(theme, cx))
        } else {
            self.empty_state(theme, cx)
        };

        div()
            .flex_1()
            .min_w(px(0.0))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.canvas())
            .child(canvas)
    }

    fn empty_state(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap_4()
            .p_8()
            .child(
                div()
                    .size(px(110.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(32.0))
                    .border_1()
                    .border_color(theme.border())
                    .bg(theme.surface())
                    .text_color(theme.accent())
                    .text_3xl()
                    .child("刷り"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("A quiet space before the paper"),
                    )
                    .child(
                        div()
                            .max_w(px(420.0))
                            .text_center()
                            .text_sm()
                            .text_color(theme.muted())
                            .child(
                                "Drop a PDF, image, or comic archive anywhere in this window. Suri will preview it instantly and send it straight to CUPS.",
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        self.button(theme, "empty-open", "Open documents", ButtonKind::Primary, cx)
                            .on_click(self.click(Action::OpenFiles, cx)),
                    )
                    .child(
                        self.button(theme, "empty-paste", "Paste from clipboard", ButtonKind::Secondary, cx)
                            .on_click(self.click(Action::Paste, cx)),
                    )
                    .child(
                        self.button(theme, "empty-scan", "Scan a page", ButtonKind::Ghost, cx)
                            .on_click(self.click(Action::ShowScan, cx)),
                    ),
            )
            .child(
                div()
                    .mt_4()
                    .flex()
                    .items_center()
                    .gap_5()
                    .text_xs()
                    .text_color(theme.faint())
                    .child("Ctrl+O  Open")
                    .child("Ctrl+V  Paste")
                    .child("Ctrl+P  Print")
                    .child("← →  Pages"),
            )
    }

    fn thumbnail_strip(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let Some(document) = self.active_document() else {
            return div();
        };
        let id = document.id;
        let current = self.preview.page;
        let count = document.page_count();
        div()
            .flex_none()
            .h(px(102.0))
            .w_full()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .text_xs()
                    .text_color(theme.faint())
                    .child("PAGES")
                    .child(format!("{count} total")),
            )
            .child(
                div()
                    .id("thumbnail-strip")
                    .flex_1()
                    .overflow_scroll()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .children((0..count).map(|page| {
                        let selected = page == current;
                        let thumbnail = self
                            .thumbnails
                            .get(&(id, page))
                            .map(|image| img(image.clone()).size_full().object_fit(ObjectFit::Contain));
                        let has_thumbnail = thumbnail.is_some();
                        div()
                            .id(("thumbnail", page))
                            .flex_none()
                            .w(px(58.0))
                            .h(px(76.0))
                            .p_0p5()
                            .rounded(px(theme.radius_small()))
                            .border_1()
                            .border_color(if selected {
                                theme.accent()
                            } else {
                                theme.border()
                            })
                            .bg(if selected { theme.selection() } else { theme.surface() })
                            .overflow_hidden()
                            .cursor_pointer()
                            .hover(|thumb| thumb.border_color(theme.accent_soft(0.7)))
                            .on_click(self.click(Action::SelectPage(page), cx))
                            .when_some(thumbnail, |card, image| card.child(image))
                            .when(!has_thumbnail, |card| {
                                card.flex()
                                    .items_center()
                                    .justify_center()
                                    .text_xs()
                                    .text_color(theme.faint())
                                    .child(format!("{}", page + 1))
                            })
                    })),
            )
    }

    fn settings_panel(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let Some(settings) = self.settings.as_ref() else {
            return div()
                .flex_none()
                .w(px(326.0))
                .h_full()
                .border_l_1()
                .border_color(theme.border())
                .bg(theme.surface())
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .p_6()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child("Print setup"),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted())
                        .text_center()
                        .child("Open a document to reveal paper, layout, and driver controls."),
                );
        };

        let count = self
            .active_document()
            .map(|document| document.page_count())
            .unwrap_or(0);

        let mut content = div().flex().flex_col().px_4().pb_4();
        content = content.child(section_title_block(theme, "Copies", None)).child(
            stepper(
                theme,
                "copies",
                &settings.copies.to_string(),
                self.click(Action::NudgeCopies(-1), cx),
                self.click(Action::NudgeCopies(1), cx),
            ),
        );

        content = content
            .child(section_title_block(theme, "Pages", Some(format!("{count} pages"))))
            .child(self.segmented(
                theme,
                cx,
                vec![
                    ("All", settings.pages == PageSelection::All, Some(Action::SetPages(PageSelection::All))),
                    ("Range", settings.pages == PageSelection::Range, Some(Action::SetPages(PageSelection::Range))),
                    ("Odd", settings.pages == PageSelection::Odd, Some(Action::SetPages(PageSelection::Odd))),
                    ("Even", settings.pages == PageSelection::Even, Some(Action::SetPages(PageSelection::Even))),
                ],
            ))
            .when(settings.pages == PageSelection::Range, |section| {
                section.child(
                    div()
                        .mt_2()
                        .flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted())
                                        .child("From"),
                                )
                                .child(stepper(
                                    theme,
                                    "page-from",
                                    &settings.page_from.to_string(),
                                    self.click(Action::NudgePageFrom(-1), cx),
                                    self.click(Action::NudgePageFrom(1), cx),
                                )),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted())
                                        .child("To"),
                                )
                                .child(stepper(
                                    theme,
                                    "page-to",
                                    &settings.page_to.to_string(),
                                    self.click(Action::NudgePageTo(-1), cx),
                                    self.click(Action::NudgePageTo(1), cx),
                                )),
                        ),
                )
            });

        content = content
            .child(section_title_block(theme, "Paper", None))
            .child(choice_row(
                theme,
                "paper-size",
                "Size",
                settings.media.label_with_size(),
                self.click(Action::OpenPicker(PickerTarget::Media), cx),
            ))
            .child(
                div()
                    .mt_2()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(theme.muted())
                            .child("Orientation"),
                    )
                    .child(
                        self.segmented(
                            theme,
                            cx,
                            vec![
                                ("Portrait", settings.orientation == Orientation::Portrait, Some(Action::SetOrientation(Orientation::Portrait))),
                                ("Landscape", settings.orientation == Orientation::Landscape, Some(Action::SetOrientation(Orientation::Landscape))),
                            ],
                        ),
                    ),
            );

        content = content
            .child(section_title_block(theme, "Layout", None))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted())
                            .child("Pages per sheet"),
                    )
                    .child(
                        self.segmented(
                            theme,
                            cx,
                            NUp::ALL
                                .iter()
                                .map(|nup| (nup.label(), settings.nup == *nup, Some(Action::SetNUp(*nup))))
                                .collect(),
                        ),
                    ),
            )
            .child(
                div()
                    .mt_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted())
                            .child("Two-sided"),
                    )
                    .child(
                        self.segmented(
                            theme,
                            cx,
                            vec![
                                ("Off", settings.duplex == Duplex::Off, Some(Action::SetDuplex(Duplex::Off))),
                                ("Long edge", settings.duplex == Duplex::LongEdge, self.capabilities.supports_duplex.then_some(Action::SetDuplex(Duplex::LongEdge))),
                                ("Short edge", settings.duplex == Duplex::ShortEdge, self.capabilities.supports_duplex.then_some(Action::SetDuplex(Duplex::ShortEdge))),
                            ],
                        ),
                    ),
            )
            .child(
                div()
                    .mt_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted())
                            .child("Scale"),
                    )
                    .child(
                        self.segmented(
                            theme,
                            cx,
                            vec![
                                ("Fit", settings.scale == Scale::Fit, Some(Action::SetScale(Scale::Fit))),
                                ("Fill", settings.scale == Scale::Fill, Some(Action::SetScale(Scale::Fill))),
                                ("Actual", settings.scale == Scale::Actual, Some(Action::SetScale(Scale::Actual))),
                            ],
                        ),
                    ),
            )
            .child(toggle_row(
                theme,
                "reverse",
                "Reverse page order",
                settings.reverse,
                self.click(Action::ToggleReverse, cx),
            ))
            .child(toggle_row(
                theme,
                "borderless",
                "Borderless printing",
                settings.borderless,
                self.click(Action::ToggleBorderless, cx),
            ));

        content = content
            .child(section_title_block(theme, "Output", None))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted())
                            .child("Color"),
                    )
                    .child(
                        self.segmented(
                            theme,
                            cx,
                            vec![
                                ("Auto", settings.color == ColorMode::Auto, Some(Action::SetColor(ColorMode::Auto))),
                                ("Color", settings.color == ColorMode::Color, self.capabilities.supports_color.then_some(Action::SetColor(ColorMode::Color))),
                                ("Gray", settings.color == ColorMode::Grayscale, Some(Action::SetColor(ColorMode::Grayscale))),
                            ],
                        ),
                    ),
            )
            .child(
                div()
                    .mt_3()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted())
                            .child("Quality"),
                    )
                    .child(
                        self.segmented(
                            theme,
                            cx,
                            vec![
                                ("Draft", settings.quality == crate::document::printable::PrintQuality::Draft, Some(Action::SetQuality(crate::document::printable::PrintQuality::Draft))),
                                ("Normal", settings.quality == crate::document::printable::PrintQuality::Normal, Some(Action::SetQuality(crate::document::printable::PrintQuality::Normal))),
                                ("High", settings.quality == crate::document::printable::PrintQuality::High, Some(Action::SetQuality(crate::document::printable::PrintQuality::High))),
                            ],
                        ),
                    ),
            );

        if !self.capabilities.media_types.is_empty() {
            content = content.child(choice_row(
                theme,
                "media-type",
                "Media type",
                selected_choice(&self.capabilities.media_types, settings.media_type.as_deref()),
                self.click(Action::OpenPicker(PickerTarget::MediaType), cx),
            ));
        }
        if !self.capabilities.input_slots.is_empty() {
            content = content.child(choice_row(
                theme,
                "input-slot",
                "Paper source",
                selected_choice(&self.capabilities.input_slots, settings.input_slot.as_deref()),
                self.click(Action::OpenPicker(PickerTarget::InputSlot), cx),
            ));
        }
        if !self.capabilities.resolutions.is_empty() {
            content = content.child(choice_row(
                theme,
                "resolution",
                "Resolution",
                selected_choice(&self.capabilities.resolutions, settings.resolution.as_deref()),
                self.click(Action::OpenPicker(PickerTarget::Resolution), cx),
            ));
        }

        if !self.capabilities.driver_options.is_empty() {
            content = content.child(section_title_block(theme, "Driver", None));
            let mut group = String::new();
            for option in &self.capabilities.driver_options {
                if option.group != group && !option.group.is_empty() {
                    group = option.group.clone();
                    content = content.child(
                        div()
                            .mt_2()
                            .text_xs()
                            .text_color(theme.faint())
                            .child(group.clone()),
                    );
                }
                let value = settings
                    .driver
                    .get(&option.keyword)
                    .and_then(|value| {
                        option
                            .choices
                            .iter()
                            .find(|choice| choice.keyword == *value)
                            .map(|choice| choice.label.clone())
                    })
                    .unwrap_or_else(|| "Printer default".to_string());
                content = content.child(choice_row(
                    theme,
                    option.keyword.clone(),
                    option.label.clone(),
                    value,
                    self.click(Action::OpenPicker(PickerTarget::Driver(option.keyword.clone())), cx),
                ));
            }
        }

        let print_label = if settings.printer.is_empty() {
            "No printer selected".to_string()
        } else if self.printing {
            "Preparing print…".to_string()
        } else {
            let copies = settings.copies;
            format!(
                "Print{}",
                if copies > 1 {
                    format!(" {copies} copies")
                } else {
                    String::new()
                }
            )
        };

        div()
            .flex_none()
            .w(px(326.0))
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(theme.border())
            .bg(theme.surface())
            .child(
                div()
                    .flex_none()
                    .px_4()
                    .pt_4()
                    .pb_3()
                    .border_b_1()
                    .border_color(theme.border())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Print setup"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted())
                                    .truncate()
                                    .child(
                                        self.selected_printer()
                                            .map(|printer| printer.display_name().to_string())
                                            .unwrap_or_else(|| "No printer".to_string()),
                                    ),
                            ),
                    )
                    .when(self.loading_capabilities, |header| {
                        header.child(
                            div()
                                .text_xs()
                                .text_color(theme.accent())
                                .child("Loading driver…"),
                        )
                    }),
            )
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(content),
            )
            .child(
                div()
                    .flex_none()
                    .p_4()
                    .border_t_1()
                    .border_color(theme.border())
                    .child(
                        self.button(
                            theme,
                            "print-large",
                            print_label,
                            ButtonKind::Primary,
                            cx,
                        )
                        .w_full()
                        .justify_center()
                        .when(!self.printing && !settings.printer.is_empty(), |button| {
                            button.on_click(self.click(Action::Print, cx))
                        }),
                    ),
            )
    }

    fn status_bar(&self, theme: &Theme) -> Div {
        let color = match self.status.tone {
            StatusTone::Info => theme.faint(),
            StatusTone::Success => theme.success(),
            StatusTone::Warning => theme.warning(),
            StatusTone::Error => theme.danger(),
        };
        div()
            .flex_none()
            .h(px(34.0))
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(theme.border())
            .bg(theme.surface())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().size(px(6.0)).rounded_full().bg(color))
                    .child(
                        div()
                            .max_w(px(680.0))
                            .truncate()
                            .text_xs()
                            .text_color(theme.muted())
                            .child(self.status.message.clone()),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .text_xs()
                    .text_color(theme.faint())
                    .child(format!(
                        "{} · {}",
                        self.selected_printer()
                            .map(|printer| printer.state.label())
                            .unwrap_or("No printer"),
                        self.theme().name
                    ))
                    .child("Ctrl+P"),
            )
    }

    fn overlay_layer(&self, theme: &Theme, cx: &mut Context<Self>) -> Option<Div> {
        match &self.overlay {
            Overlay::None => None,
            Overlay::Diagnostics => Some(self.diagnostics_overlay(theme, cx)),
            Overlay::Scan => Some(self.scan_overlay(theme, cx)),
            Overlay::Themes => Some(self.themes_overlay(theme, cx)),
            Overlay::Picker(picker) => Some(self.picker_overlay(theme, picker, cx)),
        }
    }

    fn modal(&self, theme: &Theme, width: f32, title: &str, body: Div, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p_8()
            .bg(rgba(0x000000aa))
            .occlude()
            .child(
                div()
                    .w(px(width))
                    .max_h_full()
                    .flex()
                    .flex_col()
                    .rounded(px(theme.radius_large()))
                    .border_1()
                    .border_color(theme.border())
                    .bg(theme.surface())
                    .shadow_xl()
                    .child(
                        div()
                            .flex_none()
                            .px_5()
                            .py_4()
                            .flex()
                            .items_center()
                            .justify_between()
                            .border_b_1()
                            .border_color(theme.border())
                            .child(
                                div()
                                    .text_lg()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title.to_string()),
                            )
                            .child(
                                modal_close(theme)
                                    .on_click(self.click(Action::CloseOverlay, cx)),
                            ),
                    )
                    .child(body),
            )
    }

    fn diagnostics_overlay(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex_1().min_h(px(0.0)).flex().flex_col().px_5().pb_5().pt_3();
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted())
                        .child(
                            self.diagnostics
                                .as_ref()
                                .map(|report| {
                                    format!(
                                        "{} checks · {} warnings · {} ok",
                                        report.checks.len(),
                                        report.problem_count(),
                                        report.ok_count()
                                    )
                                })
                                .unwrap_or_else(|| "Collecting system state…".to_string()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .child(
                            self.button(theme, "rerun-diagnostics", "Run again", ButtonKind::Secondary, cx)
                                .on_click(self.click(Action::RefreshDiagnostics, cx)),
                        )
                        .child(
                            self.button(theme, "copy-diagnostics", "Copy report", ButtonKind::Secondary, cx)
                                .when(self.diagnostics.is_some(), |button| {
                                    button.on_click(self.click(Action::CopyDiagnostics, cx))
                                }),
                        ),
                ),
        );

        if self.diagnostics_loading {
            body = body.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(theme.accent())
                    .child("Running CUPS, PPD, IPP, and SANE checks…"),
            );
        } else if let Some(report) = &self.diagnostics {
            let mut list = div().flex().flex_col().gap_2().py_2();
            for check in &report.checks {
                let color = match check.status {
                    CheckStatus::Ok => theme.success(),
                    CheckStatus::Warn => theme.warning(),
                    CheckStatus::Fail => theme.danger(),
                    CheckStatus::Info => theme.accent(),
                };
                list = list.child(
                    div()
                        .p_3()
                        .rounded(px(theme.radius_medium()))
                        .border_1()
                        .border_color(theme.border())
                        .bg(theme.canvas())
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .px_1p5()
                                        .py_0p5()
                                        .rounded(px(theme.radius_small()))
                                        .bg(color)
                                        .text_color(theme.canvas())
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(check.status.label()),
                                )
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(check.title.clone()),
                                ),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted())
                                .child(check.detail.clone()),
                        ),
                );
            }
            body = body.child(
                div()
                    .id("diagnostics-scroll")
                    .flex_1()
                    .min_h(px(0.0))
                    .overflow_y_scroll()
                    .child(list),
            );
        } else {
            body = body.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_sm()
                    .text_color(theme.muted())
                    .child("No diagnostics have been collected yet."),
            );
        }

        self.modal(theme, 720.0, "Diagnostics", body, cx)
    }

    fn scan_overlay(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex_1().min_h(px(0.0)).flex().flex_col().gap_3().px_5().py_4();

        let device_label = self
            .scan
            .devices
            .get(self.scan.selected)
            .map(|device| device.label())
            .unwrap_or_else(|| {
                if self.scan.loading_devices {
                    "Looking for scanners…".to_string()
                } else {
                    "No scanner detected".to_string()
                }
            });

        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_0p5()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted())
                                .child("Scanner"),
                        )
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::MEDIUM)
                                .child(device_label),
                        ),
                )
                .when(self.scan.devices.len() > 1, |row| {
                    row.child(
                        nav_button(theme, "scan-prev", "‹", self.scan.selected > 0)
                            .on_click(self.click(
                                Action::SelectScanDevice(self.scan.selected.saturating_sub(1)),
                                cx,
                            )),
                    )
                    .child(
                        nav_button(theme, "scan-next", "›", self.scan.selected + 1 < self.scan.devices.len())
                            .on_click(self.click(
                                Action::SelectScanDevice(self.scan.selected + 1),
                                cx,
                            )),
                    )
                })
                .child(
                    self.button(theme, "scan-refresh", "Refresh", ButtonKind::Secondary, cx)
                        .on_click(self.click(Action::RefreshScanners, cx)),
                ),
        );

        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted())
                        .child("Color mode"),
                )
                .child(self.segmented(
                    theme,
                    cx,
                    self.scan
                        .capabilities
                        .modes
                        .iter()
                        .map(|mode| {
                            (
                                mode.label(),
                                self.scan.mode == *mode,
                                Some(Action::SetScanMode(*mode)),
                            )
                        })
                        .collect(),
                )),
        );

        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted())
                        .child("Resolution"),
                )
                .child(self.segmented(
                    theme,
                    cx,
                    self.scan
                        .capabilities
                        .resolutions
                        .iter()
                        .take(8)
                        .map(|resolution| {
                            (
                                format!("{resolution} dpi"),
                                self.scan.resolution == *resolution,
                                Some(Action::SetScanResolution(*resolution)),
                            )
                        })
                        .collect(),
                )),
        );

        if self.scan.capabilities.sources.len() > 1 {
            body = body.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted())
                            .child("Source"),
                    )
                    .child(self.segmented(
                        theme,
                        cx,
                        self.scan
                            .capabilities
                            .sources
                            .iter()
                            .map(|source| {
                                (
                                    source.clone(),
                                    self.scan.source.as_deref() == Some(source.as_str()),
                                    Some(Action::SetScanSource(Some(source.clone()))),
                                )
                            })
                            .collect(),
                    )),
            );
        }

        let preview = if self.scan.busy {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme.accent())
                .child("Scanning…")
        } else if let Some(image) = &self.scan.preview {
            div()
                .flex_1()
                .min_h(px(0.0))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    img(image.clone())
                        .max_w_full()
                        .max_h_full()
                        .object_fit(ObjectFit::Contain),
                )
        } else {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(theme.muted())
                .child("Place a page on the scanner and start a scan.")
        };

        body = body.child(
            div()
                .flex_1()
                .min_h(px(200.0))
                .w_full()
                .rounded(px(theme.radius_medium()))
                .border_1()
                .border_color(theme.border())
                .bg(theme.backdrop())
                .p_3()
                .child(preview),
        );

        if let Some(error) = &self.scan.error {
            body = body.child(
                div()
                    .text_xs()
                    .text_color(theme.danger())
                    .child(error.clone()),
            );
        }

        body = body.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    self.button(theme, "scan-start", if self.scan.busy { "Scanning…" } else { "Start scan" }, ButtonKind::Primary, cx)
                        .when(!self.scan.busy && !self.scan.devices.is_empty(), |button| {
                            button.on_click(self.click(Action::StartScan, cx))
                        }),
                )
                .child(
                    self.button(theme, "scan-add", "Add to queue", ButtonKind::Secondary, cx)
                        .when(self.scan.result.is_some(), |button| {
                            button.on_click(self.click(Action::AddScan, cx))
                        }),
                ),
        );

        self.modal(theme, 700.0, "Scan a page", body, cx)
    }

    fn themes_overlay(&self, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex_1().min_h(px(0.0)).flex().flex_col().px_5().py_4().gap_3();
        body = body.child(
            div()
                .text_xs()
                .text_color(theme.muted())
                .child("Themes are plain JSON. Add your own to ~/.config/suri/themes."),
        );
        let mut list = div().flex().flex_col().gap_2();
        for (index, candidate) in self.themes.iter().enumerate() {
            let selected = index == self.theme_index;
            let accent = gpui::rgb(candidate.colors.accent);
            let canvas = gpui::rgb(candidate.colors.canvas);
            let raised = gpui::rgb(candidate.colors.raised);
            list = list.child(
                div()
                    .id(("theme", index))
                    .p_2p5()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(theme.radius_medium()))
                    .border_1()
                    .border_color(if selected {
                        theme.accent()
                    } else {
                        theme.border()
                    })
                    .bg(if selected { theme.raised() } else { theme.canvas() })
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.raised()))
                    .on_click(self.click(Action::SelectTheme(index), cx))
                    .child(
                        div()
                            .flex_none()
                            .w(px(74.0))
                            .h(px(42.0))
                            .rounded(px(theme.radius_small()))
                            .border_1()
                            .border_color(theme.border())
                            .bg(canvas)
                            .flex()
                            .items_end()
                            .gap_1()
                            .p_1p5()
                            .child(div().w(px(14.0)).h(px(22.0)).rounded(px(3.0)).bg(raised))
                            .child(div().w(px(14.0)).h(px(30.0)).rounded(px(3.0)).bg(accent)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(candidate.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme.muted())
                                    .child(format!("{:?} · JSON theme", candidate.appearance)),
                            ),
                    )
                    .when(selected, |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(theme.accent())
                                .child("ACTIVE"),
                        )
                    }),
            );
        }
        body = body.child(
            div()
                .id("themes-scroll")
                .flex_1()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .child(list),
        );
        self.modal(theme, 540.0, "Themes", body, cx)
    }

    fn picker_overlay(
        &self,
        theme: &Theme,
        picker: &crate::app::Picker,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut list = div().flex().flex_col().gap_1();
        for option in &picker.options {
            list = list.child(
                div()
                    .id(SharedString::from(format!("picker-{}", option.value)))
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .justify_between()
                    .rounded(px(theme.radius_small()))
                    .border_1()
                    .border_color(if option.selected {
                        theme.accent_soft(0.5)
                    } else {
                        theme.border()
                    })
                    .bg(if option.selected { theme.raised() } else { theme.canvas() })
                    .cursor_pointer()
                    .hover(|row| row.bg(theme.raised()))
                    .on_click(self.click(Action::ChoosePicker(option.value.clone()), cx))
                    .child(
                        div()
                            .text_sm()
                            .when(option.selected, |text| text.text_color(theme.accent()))
                            .child(option.label.clone()),
                    )
                    .when(option.selected, |row| {
                        row.child(
                            div()
                                .text_xs()
                                .text_color(theme.accent())
                                .child("SELECTED"),
                        )
                    }),
            );
        }
        let body = div()
            .flex_1()
            .min_h(px(0.0))
            .px_5()
            .pb_5()
            .pt_2()
            .child(
                div()
                    .id("picker-scroll")
                    .size_full()
                    .overflow_y_scroll()
                    .child(list),
            );
        self.modal(theme, 440.0, &picker.title, body, cx)
    }

    fn segmented(
        &self,
        theme: &Theme,
        cx: &mut Context<Self>,
        items: Vec<(impl Into<SharedString>, bool, Option<Action>)>,
    ) -> Div {
        let mut row = div().flex().flex_wrap().gap_1();
        for (index, (label, selected, action)) in items.into_iter().enumerate() {
            let enabled = action.is_some();
            let mut button = div()
                .id(SharedString::from(format!("segment-{index}-{selected}")))
                .px_2p5()
                .py_1()
                .rounded(px(theme.radius_small()))
                .border_1()
                .border_color(if selected {
                    theme.accent_soft(0.6)
                } else {
                    theme.border()
                })
                .bg(if selected { theme.selection() } else { theme.canvas() })
                .text_xs()
                .text_color(if selected {
                    theme.text()
                } else if enabled {
                    theme.muted()
                } else {
                    theme.faint()
                })
                .when(enabled, |button| button.cursor_pointer())
                .when(!selected && enabled, |button| {
                    button.hover(|button| button.bg(theme.raised()).text_color(theme.text()))
                })
                .when(!enabled, |button| button.opacity(0.45))
                .child(label.into());
            if let Some(action) = action {
                let click = cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                    this.action(action.clone(), window, cx)
                });
                button = button.on_click(click);
            }
            row = row.child(button);
        }
        row
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
}

impl Suri {
    fn button(
        &self,
        theme: &Theme,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        kind: ButtonKind,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let _ = cx;
        let id: SharedString = id.into();
        let label: SharedString = label.into();
        div()
            .id(id)
            .px_3()
            .py_1p5()
            .flex()
            .items_center()
            .rounded(px(theme.radius_small()))
            .border_1()
            .border_color(match kind {
                ButtonKind::Primary => theme.accent(),
                ButtonKind::Secondary => theme.border(),
                ButtonKind::Ghost => rgba(0x00000000),
            })
            .bg(match kind {
                ButtonKind::Primary => theme.accent(),
                ButtonKind::Secondary => theme.raised(),
                ButtonKind::Ghost => rgba(0x00000000),
            })
            .text_color(match kind {
                ButtonKind::Primary => theme.accent_text(),
                ButtonKind::Secondary => theme.text(),
                ButtonKind::Ghost => theme.muted(),
            })
            .text_sm()
            .cursor_pointer()
            .hover(|button| match kind {
                ButtonKind::Primary => button.opacity(0.88),
                ButtonKind::Secondary => button.bg(theme.selection()),
                ButtonKind::Ghost => button.bg(theme.raised()).text_color(theme.text()),
            })
            .child(label)
    }
}

fn section_label(theme: &Theme, title: &str) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.faint())
        .child(title.to_uppercase())
}

fn section_header(theme: &Theme, title: &str, count: Option<usize>) -> Div {
    div()
        .px_4()
        .pb_2()
        .flex()
        .items_center()
        .justify_between()
        .child(section_label(theme, title))
        .when_some(count, |header, count| {
            header.child(
                div()
                    .text_xs()
                    .text_color(theme.faint())
                    .child(format!("{count}")),
            )
        })
}

fn section_title_block(theme: &Theme, title: &str, hint: Option<String>) -> Div {
    div()
        .mt_4()
        .mb_2()
        .pt_4()
        .border_t_1()
        .border_color(theme.border())
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.to_uppercase()),
        )
        .when_some(hint, |header, hint| {
            header.child(
                div()
                    .text_xs()
                    .text_color(theme.faint())
                    .child(hint),
            )
        })
}

fn nav_button(
    theme: &Theme,
    id: &'static str,
    label: &'static str,
    enabled: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .size(px(26.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme.radius_small()))
        .border_1()
        .border_color(theme.border())
        .bg(theme.surface())
        .text_sm()
        .text_color(if enabled { theme.text() } else { theme.faint() })
        .when(enabled, |button| {
            button.cursor_pointer().hover(|button| button.bg(theme.raised()))
        })
        .child(label)
}

fn modal_close(theme: &Theme) -> gpui::Stateful<Div> {
    div()
        .id("modal-close")
        .size(px(28.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(theme.radius_small()))
        .text_color(theme.muted())
        .cursor_pointer()
        .hover(|button| button.bg(theme.raised()).text_color(theme.text()))
        .child("×")
}

fn stepper(
    theme: &Theme,
    id: &'static str,
    value: &str,
    decrease: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
    increase: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> Div {
    div()
        .w_full()
        .h(px(34.0))
        .flex()
        .items_center()
        .justify_between()
        .rounded(px(theme.radius_small()))
        .border_1()
        .border_color(theme.border())
        .bg(theme.canvas())
        .child(
            div()
                .id(SharedString::from(format!("{id}-minus")))
                .px_3()
                .h_full()
                .flex()
                .items_center()
                .text_sm()
                .text_color(theme.muted())
                .cursor_pointer()
                .hover(|button| button.bg(theme.raised()).text_color(theme.text()))
                .on_click(decrease)
                .child("−"),
        )
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::MEDIUM)
                .child(value.to_string()),
        )
        .child(
            div()
                .id(SharedString::from(format!("{id}-plus")))
                .px_3()
                .h_full()
                .flex()
                .items_center()
                .text_sm()
                .text_color(theme.muted())
                .cursor_pointer()
                .hover(|button| button.bg(theme.raised()).text_color(theme.text()))
                .on_click(increase)
                .child("+"),
        )
}

fn choice_row(
    theme: &Theme,
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    value: String,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    let id: SharedString = id.into();
    div()
        .id(id)
        .mt_2()
        .px_3()
        .py_2()
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
        .rounded(px(theme.radius_small()))
        .border_1()
        .border_color(theme.border())
        .bg(theme.canvas())
        .cursor_pointer()
        .hover(|row| row.bg(theme.raised()))
        .on_click(on_click)
        .child(
            div()
                .text_xs()
                .text_color(theme.muted())
                .child(label.into()),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .max_w(px(178.0))
                        .truncate()
                        .text_xs()
                        .text_color(theme.text())
                        .child(value),
                )
                .child(div().text_xs().text_color(theme.faint()).child("›")),
        )
}

fn toggle_row(
    theme: &Theme,
    id: &'static str,
    label: &'static str,
    value: bool,
    on_click: impl Fn(&gpui::ClickEvent, &mut Window, &mut gpui::App) + 'static,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .mt_3()
        .flex()
        .items_center()
        .justify_between()
        .cursor_pointer()
        .on_click(on_click)
        .child(
            div()
                .text_xs()
                .text_color(theme.muted())
                .child(label),
        )
        .child(
            div()
                .w(px(34.0))
                .h(px(19.0))
                .p_0p5()
                .flex()
                .items_center()
                .rounded_full()
                .bg(if value { theme.accent() } else { theme.raised() })
                .border_1()
                .border_color(if value { theme.accent() } else { theme.border() })
                .child(
                    div()
                        .size(px(13.0))
                        .rounded_full()
                        .bg(if value { theme.accent_text() } else { theme.faint() })
                        .when(value, |knob| knob.ml(px(15.0))),
                ),
        )
}

fn selected_choice(choices: &[crate::print::ppd::PpdChoice], selected: Option<&str>) -> String {
    selected
        .and_then(|selected| {
            choices
                .iter()
                .find(|choice| choice.keyword == selected)
                .map(|choice| choice.label.clone())
        })
        .unwrap_or_else(|| "Printer default".to_string())
}
