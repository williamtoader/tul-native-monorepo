use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Sizable as _};
use gpui_kit::{
    div, px, rgb, Context, InteractiveElement, IntoElement, ParentElement, Render,
    StatefulInteractiveElement, Styled, Window,
};
use tul_gpui::ComponentContext;
use tul_store::Store;
use tul_style::{StyleEngine, StyleNodeRef, StyleSheet};
use tul_ui::{
    apply_theme_vars, badge_pill, empty_state, h_divider, icon_button, inspector_row, kbd_shortcut,
    panel_toolbar, section, segmented_item, segmented_track, selectable_row, status_bar,
    swatch_tile, v_divider, Density, StoreEntity, StyleExt as _, GAP_L, GAP_S, PAD,
};

#[derive(Clone, Debug, PartialEq, Eq)]
struct GalleryState {
    density: Density,
    selected_row: usize,
    selected_swatch: usize,
    toggled: bool,
}

#[derive(Clone, Debug)]
enum GalleryAction {
    SetDensity(Density),
    SelectRow(usize),
    SelectSwatch(usize),
    ToggleStar,
}

fn gallery_reducer(state: &GalleryState, action: &GalleryAction) -> GalleryState {
    let mut next = state.clone();
    match action {
        GalleryAction::SetDensity(d) => next.density = *d,
        GalleryAction::SelectRow(idx) => next.selected_row = *idx,
        GalleryAction::SelectSwatch(idx) => next.selected_swatch = *idx,
        GalleryAction::ToggleStar => next.toggled = !next.toggled,
    }
    next
}

const GALLERY_CSS: &str = r##"
card.preview {
    background: var(--bg-tab);
    border-color: var(--border);
    border-width: 1px;
    border-radius: 6px;
    padding: 10px;
    gap: 6px;
}
card.preview.starred {
    border-color: var(--accent);
    border-width: 2px;
}
"##;

pub struct UiGalleryView {
    ctx: ComponentContext,
    store: StoreEntity<GalleryState, GalleryAction>,
    styles: StyleEngine,
}

impl UiGalleryView {
    pub fn new(ctx: ComponentContext) -> Self {
        let store = StoreEntity::new(
            Store::new(
                GalleryState {
                    density: Density::Compact,
                    selected_row: 0,
                    selected_swatch: 0,
                    toggled: false,
                },
                gallery_reducer,
            )
            .with_history(32),
        );
        let mut styles = StyleEngine::new();
        if let Ok(sheet) = StyleSheet::parse(GALLERY_CSS) {
            styles.add_stylesheet(sheet);
        }
        Self { ctx, store, styles }
    }
}

impl Render for UiGalleryView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        apply_theme_vars(&mut self.styles, &theme);

        let st = self.store.state().clone();
        let classes: &[&str] = if st.toggled {
            &["preview", "starred"]
        } else {
            &["preview"]
        };
        let card_style = self
            .styles
            .resolve(&[], &StyleNodeRef::new("card").with_classes(classes), None);

        let swatches = [
            rgb(0x38bdf8).into(),
            rgb(0x4ade80).into(),
            rgb(0xfbbf24).into(),
            rgb(0xf43f5e).into(),
            rgb(0xc084fc).into(),
        ];

        let toolbar = panel_toolbar(&theme)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(GAP_S))
                    .child(badge_pill("tul-ui Gallery", &theme))
                    .child(v_divider(&theme))
                    .child(
                        icon_button("gallery-pin", IconName::Star, "Toggle Starred CSS Class", st.toggled)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.store.dispatch(GalleryAction::ToggleStar, cx);
                            })),
                    )
                    .child(
                        Button::new("gallery-undo")
                            .xsmall()
                            .ghost()
                            .label("Undo")
                            .disabled(!self.store.can_undo())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.store.undo(cx);
                            })),
                    )
                    .child(
                        Button::new("gallery-redo")
                            .xsmall()
                            .ghost()
                            .label("Redo")
                            .disabled(!self.store.can_redo())
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.store.redo(cx);
                            })),
                    ),
            )
            .child(
                segmented_track(&theme)
                    .child(
                        segmented_item(
                            "density-compact",
                            "Compact",
                            None,
                            st.density == Density::Compact,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.store.dispatch(GalleryAction::SetDensity(Density::Compact), cx);
                        })),
                    )
                    .child(
                        segmented_item(
                            "density-comfortable",
                            "Comfortable",
                            None,
                            st.density == Density::Comfortable,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.store
                                .dispatch(GalleryAction::SetDensity(Density::Comfortable), cx);
                        })),
                    ),
            );

        let mut rows_col = div().flex().flex_col().gap(px(4.0));
        for (idx, label) in [
            "LayoutEngine::check_invariants",
            "WorkspaceView::render",
            "Theme::resolve",
        ]
        .iter()
        .enumerate()
        {
            let row = selectable_row(
                format!("gallery-row-{idx}"),
                st.selected_row == idx,
                st.density,
                &theme,
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.store.dispatch(GalleryAction::SelectRow(idx), cx);
            }))
            .child(div().text_size(px(12.0)).text_color(theme.text_primary).child(*label));
            rows_col = rows_col.child(row);
        }

        let mut swatch_row = div().flex().flex_row().gap(px(GAP_S));
        for (idx, color) in swatches.into_iter().enumerate() {
            swatch_row = swatch_row.child(
                swatch_tile(
                    format!("gallery-swatch-{idx}"),
                    color,
                    st.selected_swatch == idx,
                    24.0,
                    &theme,
                )
                .flex_1()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.store.dispatch(GalleryAction::SelectSwatch(idx), cx);
                })),
            );
        }

        let css_preview_card = div()
            .flex()
            .flex_col()
            .apply_style(&card_style)
            .child(
                div()
                    .text_size(px(12.0))
                    .text_color(theme.text_primary)
                    .child(if st.toggled {
                        "CSS Selector: card.preview.starred (border: var(--accent))"
                    } else {
                        "CSS Selector: card.preview (border: var(--border))"
                    }),
            );

        let body = div()
            .id("tul-ui-gallery-scroll")
            .flex_1()
            .overflow_y_scroll()
            .p(px(PAD))
            .flex()
            .flex_col()
            .gap(px(GAP_L))
            .child(section("Cascading CSS Preview (tul-style)", &theme, css_preview_card))
            .child(h_divider(&theme))
            .child(section(
                "Inspector & Shortcuts",
                &theme,
                div()
                    .flex()
                    .flex_col()
                    .gap(px(GAP_S))
                    .child(inspector_row("Command Palette", kbd_shortcut("Cmd+K", &theme), &theme))
                    .child(inspector_row("Close Tab", kbd_shortcut("Middle-Click", &theme), &theme)),
            ))
            .child(h_divider(&theme))
            .child(section("Selectable Rows (flex_none)", &theme, rows_col))
            .child(h_divider(&theme))
            .child(section("Color Swatches (WCAG Check)", &theme, swatch_row))
            .child(h_divider(&theme))
            .child(
                div().h(px(160.0)).child(empty_state(
                    IconName::LayoutDashboard,
                    "Empty State Primitive",
                    "Standardized icon badge, centered copy, and optional action button.",
                    Some(Button::new("gallery-reset").xsmall().label("Reset")),
                    &theme,
                )),
            );

        div()
            .size_full()
            .bg(theme.bg_panel)
            .flex()
            .flex_col()
            .child(toolbar)
            .child(body)
            .child(
                status_bar(&theme)
                    .child(format!("tul-store seq #{}", self.store.seq()))
                    .child(format!("Density: {:?}", st.density)),
            )
    }
}
