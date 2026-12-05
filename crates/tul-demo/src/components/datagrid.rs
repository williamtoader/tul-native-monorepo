use gpui_kit::component::table::{Table, TableBody, TableCell, TableHead, TableHeader, TableRow};
use gpui_kit::component::tag::Tag;
use gpui_kit::{
    div, px, Context, InteractiveElement, IntoElement, ParentElement, Render, SharedString,
    StatefulInteractiveElement, Styled, Window,
};
use tul_gpui::ComponentContext;

#[derive(Clone, Copy)]
enum RowStatus {
    Error,
    Active,
    Pending,
}

struct GridRow {
    id: String,
    name: String,
    status: RowStatus,
    metric: String,
}

pub struct DataGridView {
    ctx: ComponentContext,
    rows: Vec<GridRow>,
}

impl DataGridView {
    pub fn new(ctx: ComponentContext) -> Self {
        let rows = (1..=20)
            .map(|i| {
                let status = if i % 3 == 0 {
                    RowStatus::Error
                } else if i % 2 == 0 {
                    RowStatus::Active
                } else {
                    RowStatus::Pending
                };
                let metric = format!("{:.2}%", ((i * 37) % 100) as f64 + 0.42);
                GridRow {
                    id: format!("#{}", 1000 + i),
                    name: format!("Process_{}", i),
                    status,
                    metric,
                }
            })
            .collect();
        Self { ctx, rows }
    }
}

impl Render for DataGridView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.ctx.theme(cx);
        let hover_bg = theme.bg_tab_active;

        let mut body = TableBody::new();
        for (idx, row) in self.rows.iter().enumerate() {
            let status_tag = match row.status {
                RowStatus::Error => Tag::danger().outline().child("Error"),
                RowStatus::Active => Tag::success().outline().child("Active"),
                RowStatus::Pending => Tag::warning().outline().child("Pending"),
            };

            body = body.child(
                TableRow::new()
                    .id(SharedString::from(format!("grid-row-{}", idx)))
                    .hover(move |s| s.bg(hover_bg))
                    .child(TableCell::new().child(row.id.clone()))
                    .child(TableCell::new().child(row.name.clone()))
                    .child(TableCell::new().child(status_tag))
                    .child(TableCell::new().text_right().child(row.metric.clone())),
            );
        }

        div()
            .id("tul-datagrid-scroll")
            .size_full()
            .bg(theme.bg_panel)
            .p(px(8.0))
            .overflow_y_scroll()
            .child(
                Table::new()
                    .accessibility_label("Processes Data Grid")
                    .child(
                        TableHeader::new().child(
                            TableRow::new()
                                .id("grid-header")
                                .child(TableHead::new().child("ID"))
                                .child(TableHead::new().child("Name"))
                                .child(TableHead::new().child("Status"))
                                .child(TableHead::new().text_right().child("Metric")),
                        ),
                    )
                    .child(body),
            )
    }
}
