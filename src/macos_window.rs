use bevy::{
    ecs::system::NonSendMarker,
    prelude::*,
    window::{PrimaryWindow, RawHandleWrapper},
};
use block2::RcBlock;
use objc2::MainThreadMarker;
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSAutoresizingMaskOptions,
    NSBezierPath, NSColor, NSImage, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindowOrderingMode,
};
use objc2_foundation::{NSEdgeInsets, NSRect, NSSize};
use raw_window_handle::RawWindowHandle;

const CORNER_RADIUS: f64 = 16.;

pub fn style(
    primary: Single<(Entity, &RawHandleWrapper), With<PrimaryWindow>>,
    mut styled: Local<Option<Entity>>,
    _main_thread: NonSendMarker,
) {
    let (entity, handle) = *primary;
    let RawWindowHandle::AppKit(handle) = handle.get_window_handle() else {
        return;
    };
    if *styled == Some(entity) {
        return;
    }

    let mtm = MainThreadMarker::new().expect("AppKit window styling runs on the main thread");
    // The Bevy handle keeps the winit window and its content view alive on this thread.
    let content = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
    let (Some(container), Some(layer)) = (unsafe { content.superview() }, content.layer()) else {
        return;
    };
    layer.setCornerRadius(CORNER_RADIUS);
    layer.setMasksToBounds(true);

    let draw = RcBlock::new(|rect: NSRect| {
        NSColor::whiteColor().setFill();
        NSBezierPath::bezierPathWithRoundedRect_xRadius_yRadius(rect, CORNER_RADIUS, CORNER_RADIUS)
            .fill();
        true.into()
    });
    let side = CORNER_RADIUS * 2. + 2.;
    let mask = NSImage::imageWithSize_flipped_drawingHandler(NSSize::new(side, side), false, &draw);
    mask.setCapInsets(NSEdgeInsets {
        top: CORNER_RADIUS,
        left: CORNER_RADIUS,
        bottom: CORNER_RADIUS,
        right: CORNER_RADIUS,
    });

    // Insert the material under the existing winit view so its rendering and input stay attached.
    let blur = NSVisualEffectView::initWithFrame(mtm.alloc(), content.frame());
    blur.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    blur.setAppearance(
        NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }).as_deref(),
    );
    blur.setMaterial(NSVisualEffectMaterial::UnderWindowBackground);
    blur.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    blur.setState(NSVisualEffectState::Active);
    blur.setMaskImage(Some(&mask));
    container.addSubview_positioned_relativeTo(&blur, NSWindowOrderingMode::Below, Some(content));
    if let Some(window) = content.window() {
        window.invalidateShadow();
    }
    *styled = Some(entity);
}
