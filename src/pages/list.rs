//! What every page with a list shares: the header, the rows and the button that cleans up.

use crate::app::*;
use crate::engine::PruneKind;
use gpui_kit::assets::IconName;
use gpui_kit::component::button::Button;
use gpui_kit::component::{Icon, Sizable as _, h_flex};
use gpui_kit::*;

pub(super) fn eid(prefix: &str, key: &str) -> ElementId {
    ElementId::Name(format!("{prefix}-{key}").into())
}

pub(super) fn th(label: &'static str, width: Option<f32>) -> Div {
    let d = div().child(label);
    match width {
        Some(w) => d.flex_none().w(px(w)),
        None => d.flex_1().min_w_0(),
    }
}

pub(super) fn cell(width: f32) -> Div {
    div().flex_none().w(px(width)).truncate()
}

impl Portreeve {
    /// Whether there is room for the secondary columns (image, ID, mount point).
    /// When there is not, they are dropped so names are not squeezed.
    pub(super) fn wide(&self) -> bool {
        self.main_w >= 1180.
    }

    fn row_h(&self) -> f32 {
        if self.cfg.appearance.compact {
            36.
        } else {
            46.
        }
    }

    pub(super) fn list_header(&self, columns: Vec<Div>) -> Div {
        let p = self.pal;
        h_flex()
            .flex_none()
            .h(px(34.))
            .px(px(20.))
            .gap(px(12.))
            .border_b_1()
            .border_color(p.border)
            .text_size(px(11.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(p.faint)
            .children(columns)
    }

    pub(super) fn list_row(&self, id: ElementId) -> Stateful<Div> {
        let p = self.pal;
        h_flex()
            .id(id)
            .w_full()
            .h(px(self.row_h()))
            .px(px(20.))
            .gap(px(12.))
            .border_b_1()
            .border_color(p.border.opacity(0.55))
            .hover(|s| s.bg(p.hover.opacity(0.6)))
    }

    pub(super) fn prune_button(
        &self,
        kind: PruneKind,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Button {
        Button::new(eid("prune", kind.noun()))
            .small()
            .icon(Icon::new(IconName::Eraser))
            .label(label)
            .loading(self.busy.contains(&format!("prune:{kind:?}")))
            .on_click(
                cx.listener(move |this, _, window, cx| this.request(Act::Prune(kind), window, cx)),
            )
    }
}
