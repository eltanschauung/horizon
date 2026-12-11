//! The static dirt backdrop shared by the launcher and the Windows installer.
use crate::{art, classic, glass, theme::Theme, Launcher};
use gpui::{
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px, size, Bounds,
    Context, Corners, Entity, IntoElement, Render, RenderImage, Window,
};
use horizon_launcher_scenery::scene;
use std::sync::{Arc, LazyLock};

const TILE_TEXELS: u32 = 32;
const TEXEL_SIZE: f32 = 2.;
const TILE_SIZE: f32 = TILE_TEXELS as f32 * TEXEL_SIZE;
const TOP_HIGHLIGHT: f32 = 32. / 255.;
const BOTTOM_SHADE: f32 = 96. / 255.;

// OLauncher's TexturedPanel downsamples to 32×32, tiles from the origin, and draws at 2×.
static DIRT: LazyLock<image::RgbaImage> = LazyLock::new(|| {
    image::load_from_memory(include_bytes!("../assets/dirt_repeat.png"))
        .expect("bundled dirt texture is a valid PNG")
        .thumbnail_exact(TILE_TEXELS, TILE_TEXELS)
        .into_rgba8()
});

fn gradient_height(height: f32) -> f32 {
    (height / TEXEL_SIZE)
        .floor()
        .mul_add(TEXEL_SIZE, TEXEL_SIZE)
}

#[derive(Default)]
pub struct Backdrop {
    tile: Option<(f32, Arc<RenderImage>)>,
}

impl Render for Backdrop {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        if self.tile.as_ref().is_none_or(|(old, _)| *old != scale) {
            let texels: Vec<_> = DIRT.pixels().map(|pixel| pixel.0).collect();
            let tile = art::bake(
                &texels,
                TILE_TEXELS as usize,
                TILE_TEXELS as usize,
                TEXEL_SIZE,
                scale,
            );
            if let Some((_, old)) = self.tile.replace((scale, tile)) {
                let _ = window.drop_image(old);
            }
        }
        let (_, tile) = self.tile.as_ref().unwrap();
        let tile = tile.clone();

        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let tile_size = tile.size(0).width.0 as f32 / scale;
                let columns = (f32::from(bounds.size.width) / tile_size).ceil() as usize;
                let rows = (f32::from(bounds.size.height) / tile_size).ceil() as usize;
                for y in 0..rows {
                    for x in 0..columns {
                        let cell = Bounds::new(
                            bounds.origin
                                + point(px(x as f32 * tile_size), px(y as f32 * tile_size)),
                            size(px(tile_size), px(tile_size)),
                        );
                        let _ = window.paint_image(
                            bounds,
                            cell,
                            Corners::default(),
                            tile.clone(),
                            0,
                            false,
                        );
                    }
                }

                let top = Bounds::new(bounds.origin, size(bounds.size.width, px(TEXEL_SIZE)));
                let gradient = Bounds::new(
                    bounds.origin,
                    size(
                        bounds.size.width,
                        px(gradient_height(bounds.size.height.into())),
                    ),
                );
                window.paint_quad(fill(top, gpui::white().opacity(TOP_HIGHLIGHT)));
                window.paint_quad(fill(
                    gradient,
                    linear_gradient(
                        180.,
                        linear_color_stop(gpui::black().opacity(0.), 0.),
                        linear_color_stop(gpui::black().opacity(BOTTOM_SHADE), 1.),
                    ),
                ));
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// Frosted panels sample the same tiles and shade once per size or blur change.
#[derive(Default)]
pub struct DirtFrost {
    key: Option<(usize, usize, f32, f32)>,
}

impl DirtFrost {
    pub fn apply(&mut self, theme: Theme, performance: bool, window: &mut Window) {
        glass::set_look(theme.look);
        glass::set_light(!theme.dark);
        glass::set_plain(
            performance || (theme.dark && !theme.scene),
            theme.edge.or_else(|| theme.dark.then_some(classic::PANEL_EDGE)),
        );
        if !theme.glass || (!theme.look.own_sky && (!theme.dark || !theme.scene || performance)) {
            return;
        }

        const SAMPLE: f32 = 4.;
        let viewport = window.viewport_size();
        let width = (f32::from(viewport.width) / SAMPLE).ceil() as usize;
        let height = (f32::from(viewport.height) / SAMPLE).ceil() as usize;
        if width == 0 || height == 0 {
            return;
        }
        let shade_height = gradient_height(viewport.height.into());
        let blur = theme.look.blur;
        let key = (width, height, shade_height, blur);
        if self.key == Some(key) {
            return;
        }
        self.key = Some(key);

        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            let screen_y = (y as f32 + 0.5) * SAMPLE;
            let ty = ((screen_y % TILE_SIZE) / TEXEL_SIZE) as u32;
            let shade = (screen_y / shade_height).min(1.) * BOTTOM_SHADE;
            for x in 0..width {
                let tx = (((x as f32 + 0.5) * SAMPLE % TILE_SIZE) / TEXEL_SIZE) as u32;
                let pixel = DIRT.get_pixel(tx, ty);
                pixels.push(std::array::from_fn(|i| {
                    f64::from(pixel[i]) / 255. * f64::from(1. - shade)
                }));
            }
        }
        glass::put_backdrop(
            scene::Backdrop::from_texels(&pixels, width, height, SAMPLE.into(), blur.into(), true),
            None,
        );
    }
}

pub struct Shell {
    backdrop: Entity<Backdrop>,
    launcher: Entity<Launcher>,
}

impl Shell {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            backdrop: cx.new(|_| Backdrop::default()),
            launcher: cx.new(|cx| Launcher::new(window, cx)),
        }
    }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .size_full()
            .child(self.backdrop.clone())
            .child(self.launcher.clone())
    }
}
