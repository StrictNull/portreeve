//! The dashboard: cards that the user can move, hide and bring back.

mod arrange;
mod cards;

use crate::app::*;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

impl Portreeve {
    pub fn dashboard_page(&mut self, cx: &mut Context<Self>) -> impl IntoElement {
        if !matches!(self.conn, ConnState::Connected(_)) {
            return div().into_any_element();
        }
        // Sections are shown in the order, and only if, the config lists them.
        let edit = self.dash_edit;
        let order = arrange::order(&self.cfg.dashboard.widgets);
        let mut sections: Vec<AnyElement> = Vec::new();
        let mut at = 0;
        while at < order.len() {
            let key = order[at];
            let next = order.get(at + 1).copied();
            let pair = matches!(
                (key, next),
                ("running", Some("engine")) | ("engine", Some("running"))
            );
            if !edit && pair {
                // The list and the engine card share a row when they are neighbours.
                let both: Vec<AnyElement> = [key, next.unwrap()]
                    .iter()
                    .filter_map(|k| self.dashboard_section(k, cx))
                    .collect();
                sections.push(side_by_side(both));
                at += 2;
                continue;
            }
            at += 1;
            let Some(element) = self.dashboard_section(key, cx) else {
                continue;
            };
            let element = if matches!(key, "running" | "engine") {
                side_by_side(vec![element])
            } else {
                element
            };
            if !edit {
                sections.push(element);
                continue;
            }
            let ends = (at == 1, at == order.len());
            sections.push(self.arrange_frame(key, ends, element, cx));
        }

        div()
            .id("dashboard")
            .flex_1()
            .overflow_y_scroll()
            .child(
                v_flex()
                    .px(px(20.))
                    .pt(px(10.))
                    .pb(px(20.))
                    .gap(px(14.))
                    .child(self.dashboard_toolbar(&order, cx))
                    .children(sections),
            )
            .into_any_element()
    }

    fn dashboard_section(&self, key: &str, cx: &mut Context<Self>) -> Option<AnyElement> {
        Some(match key {
            "counts" => self.counts_card(cx).into_any_element(),
            "usage" => self.usage_card().into_any_element(),
            "running" => self.running_card(cx).into_any_element(),
            "engine" => self.engine_card().into_any_element(),
            "cleanup" => self.cleanup_card(cx).into_any_element(),
            _ => return None,
        })
    }
}

fn side_by_side(children: Vec<AnyElement>) -> AnyElement {
    h_flex()
        .items_start()
        .gap(px(16.))
        .flex_wrap()
        .children(children)
        .into_any_element()
}
