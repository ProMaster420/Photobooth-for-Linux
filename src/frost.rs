//! A box with frosted glass behind its children. GTK CSS has no backdrop blur, so the picture
//! underneath (live preview or the photo/video being viewed) is drawn again, blurred and clipped.
use gtk::{gdk, glib, graphene, gsk, prelude::*, subclass::prelude::*};
use std::cell::Cell;

mod imp {
    use super::*;
    #[derive(Default)]
    pub struct Frost { pub radius: Cell<f32>, pub follows_theme: Cell<bool> }

    #[glib::object_subclass]
    impl ObjectSubclass for Frost {
        const NAME: &'static str = "BoothFrost";
        type Type = super::Frost;
        type ParentType = gtk::Box;
    }
    impl ObjectImpl for Frost {
        fn constructed(&self) {
            self.parent_constructed();
            // The video behind moves every frame; only runs while the widget is on screen.
            let last = Cell::new(0);
            self.obj().add_tick_callback(move |w, clock| {
                if clock.frame_time() - last.get() >= 30_000 { last.set(clock.frame_time()); w.queue_draw(); }
                glib::ControlFlow::Continue
            });
        }
    }
    impl BoxImpl for Frost {}
    impl WidgetImpl for Frost {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let me = self.obj();
            let me: &gtk::Widget = me.upcast_ref();
            let Some(area) = me.compute_bounds(me) else { return self.parent_snapshot(snapshot) };
            let radius = self.radius.get();
            let corner = graphene::Size::new(radius, radius);
            snapshot.push_rounded_clip(&gsk::RoundedRect::new(area, corner, corner, corner, corner));
            snapshot.append_color(&gdk::RGBA::BLACK, &area);
            // The topmost picture drawn below this box in the same overlay.
            let mut source = None;
            let mut child = me.parent().and_then(|p| p.first_child());
            while let Some(w) = child {
                if &w == me { break; }
                child = w.next_sibling();
                if let Ok(p) = w.downcast::<gtk::Picture>() {
                    if p.is_mapped() && p.paintable().is_some() { source = Some(p); }
                }
            }
            if let Some((picture, Some(bounds))) = source.as_ref().map(|p| (p, p.compute_bounds(me))) {
                if let Some(paintable) = picture.paintable() {
                    let w = paintable.intrinsic_width().max(1) as f32;
                    let h = paintable.intrinsic_height().max(1) as f32;
                    let scale = ((bounds.width() + 72.0) / w).max((bounds.height() + 72.0) / h); // "cover" fit, plus blur margin
                    let (dw, dh) = (w * scale, h * scale);
                    snapshot.push_blur(36.0);
                    snapshot.push_clip(&graphene::Rect::new(area.x() - 36.0, area.y() - 36.0, area.width() + 72.0, area.height() + 72.0));
                    snapshot.save();
                    snapshot.translate(&graphene::Point::new(bounds.x() + (bounds.width() - dw) / 2.0, bounds.y() + (bounds.height() - dh) / 2.0));
                    paintable.snapshot(snapshot, dw.into(), dh.into());
                    snapshot.restore();
                    snapshot.pop();
                    snapshot.pop();
                }
            }
            let light = self.follows_theme.get() && me.root().is_some_and(|r| r.has_css_class("light"));
            let tint = if light { gdk::RGBA::new(1.0, 1.0, 1.0, 0.45) } else { gdk::RGBA::new(0.1, 0.1, 0.11, 0.38) };
            snapshot.append_color(&tint, &area);
            snapshot.pop();
            self.parent_snapshot(snapshot);
        }
    }
}

glib::wrapper! {
    pub struct Frost(ObjectSubclass<imp::Frost>) @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

/// `follows_theme`: a light tint in light appearance; otherwise always dark (for white controls).
pub fn frosted(orientation: gtk::Orientation, radius: f32, follows_theme: bool) -> gtk::Box {
    let frost: Frost = glib::Object::builder().property("orientation", orientation).build();
    frost.imp().radius.set(radius);
    frost.imp().follows_theme.set(follows_theme);
    frost.upcast()
}
