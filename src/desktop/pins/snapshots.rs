//! Stack order belongs to the UI. Workers only encode a shared base or
//! write one immutable PNG, so a close never has to wait for a restore.
use super::*;

pub(super) fn pending(cx: &App, base: &Arc<RgbaImage>) -> Option<Rc<Encoding>> {
    state(cx)
        .pins
        .encoding
        .iter()
        .rev()
        .find(|job| std::ptr::eq(job.base.as_ptr(), Arc::as_ptr(base)))
        .cloned()
}

pub(super) fn encode<T: Send + 'static>(
    cx: &mut App,
    base: Arc<RgbaImage>,
    prepare: impl FnOnce(&RgbaImage) -> image::ImageResult<T> + Send + 'static,
    finish: impl FnOnce(&mut App, &RgbaImage, T) -> history::Png + 'static,
) {
    let job = Rc::new(Encoding {
        base: Arc::downgrade(&base),
        png: OnceCell::new(),
    });
    edit(cx).pins.encoding.push(job.clone());
    run_background(
        cx,
        move || {
            let result = prepare(&base);
            (base, result)
        },
        move |cx, (base, result)| {
            edit(cx)
                .pins
                .encoding
                .retain(|other| !Rc::ptr_eq(other, &job));
            match result {
                Ok(prepared) => {
                    let png = finish(cx, &base, prepared);
                    if edit(cx).pins.restore.resolve(&base, &png) {
                        spill(cx);
                    }
                    let _ = job.png.set(png);
                }
                Err(e) => log::warn!("pin encoding: {e}"),
            }
        },
    );
}

pub(super) fn save(
    cx: &mut App,
    mut card: Payload,
    transform: Transform,
    encoding: Option<Rc<Encoding>>,
) {
    if let Payload::Image { base, original } = &mut card
        && original.is_none()
    {
        *original = encoding.and_then(|job| job.png.get().cloned());
        if original.is_none() && pending(cx, base).is_none() {
            encode(cx, base.clone(), history::encode, |_, _, png| png);
        }
    }
    edit(cx).pins.restore.stage(card, transform);
    spill(cx);
}

fn spill(cx: &mut App) {
    let s = state(cx);
    if s.pins.spilling {
        return;
    }
    let Some(write) = s.pins.restore.spill_job(s.paths.temp()) else {
        return;
    };
    edit(cx).pins.spilling = true;
    run_background(cx, write, |cx, result| {
        edit(cx).pins.spilling = false;
        match result {
            Ok(file) => {
                edit(cx).pins.restore.finish_spill(file);
                spill(cx);
            }
            Err(e) => log::warn!("pin snapshot retained in RAM: {:?}", e.kind()),
        }
    });
}
