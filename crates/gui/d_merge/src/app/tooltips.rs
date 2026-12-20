//! Native tooltips from ActivityBar, SearchView, CutHover and markdown all use
//! egui's popup frame. Replace only its fill, keeping the shadow, border and text.
use egui::{Context, LayerId, Order, Shape};
use egui_glass::{Palette, frost};

fn painted(ctx: &Context) -> Vec<LayerId> {
    let mut layers = ctx.memory(|m| m.layer_ids().filter(|id| id.order == Order::Tooltip).collect::<Vec<_>>());
    layers.retain(|id| ctx.graphics(|g| g.get(*id).is_some_and(|list| !list.is_empty())));
    layers
}

pub(super) fn paint_glass(ctx: &Context) {
    for id in painted(ctx) {
        // Drag previews also use the tooltip order, but are not popup areas.
        if egui::AreaState::load(ctx, id.id).is_none() {
            continue;
        }
        // Frame::paint emits either the frame alone or [shadow, frame].
        let frame = ctx.graphics(|g| {
            let mut entries = g.get(id)?.all_entries();
            let frame = match &entries.next()?.shape {
                Shape::Rect(rect) => rect,
                Shape::Vec(parts) => match parts.last()? {
                    Shape::Rect(rect) => rect,
                    _ => return None,
                },
                _ => return None,
            };
            // The code editor paints its own glass immediately after the frame.
            if let Some(Shape::Vec(parts)) = entries.next().map(|entry| &entry.shape)
                && matches!(parts.first(), Some(Shape::Rect(fill)) if fill.rect == frame.rect)
            {
                return None;
            }
            Some(frame.clone())
        });
        let Some(mut frame) = frame else { continue };
        let mut background = frost::popup_background(ctx, frame.rect, frame.corner_radius, &Palette::get(ctx));
        frame.fill = egui::Color32::TRANSPARENT;
        background.push(Shape::Rect(frame));
        ctx.graphics_mut(|g| {
            g.entry(id).mutate_shape(egui::layers::ShapeIdx(0), |entry| {
                let replacement = Shape::Vec(background);
                if let Shape::Vec(parts) = &mut entry.shape {
                    if let Some(last) = parts.last_mut() {
                        *last = replacement;
                    }
                } else {
                    entry.shape = replacement;
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_tooltip_gets_an_opaque_background_without_wallpaper() {
        let ctx = Context::default();
        let palette = Palette::dark();
        Palette::install(&ctx, palette, palette, 1.0);
        let mut found = false;
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let button = ui.button("Object");
                egui::Tooltip::for_widget(&button).show(|ui| {
                    egui_widgets::markdown::hover_markdown(ui, "Full `name`");
                });
                paint_glass(&ctx);
                for id in painted(&ctx) {
                    found |= ctx.graphics(|g| {
                        let first = &g.get(id).unwrap().all_entries().next().unwrap().shape;
                        has_background(first)
                    });
                }
            });
            output.textures_delta.clear();
        }
        assert!(found);
    }

    fn has_background(shape: &Shape) -> bool {
        let Shape::Vec(parts) = shape else { return false };
        matches!(parts.as_slice(), [Shape::Rect(fill), Shape::Rect(border)]
            if fill.fill.a() == 255 && border.fill == egui::Color32::TRANSPARENT)
            || parts.iter().any(has_background)
    }
}
