//! Layout and small, local drawings for the editor. No animation clock runs in the application.
use super::Message;
use iced::widget::canvas::{self, Action, Cache, Frame, Geometry, Path, Program, Stroke};
use iced::{Color, Element, Event, Point, Rectangle, Renderer, Size, Theme, mouse, window};
use std::cell::Cell;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub(super) struct Layout {
    pub left: f32,
    pub right: f32,
    pub editor: f32,
    pub gap: f32,
}

impl Layout {
    pub fn new(size: Size) -> Self {
        // Keep the text and connection controls legible on a laptop. Let the
        // editor grow with a taller window without pushing the file actions away.
        let gap = if size.width < 1100.0 { 8.0 } else { 14.0 };
        let left = (size.width * 0.272).clamp(284.0, 412.0);
        let right = (size.width * 0.249).clamp(276.0, 362.0);
        let editor = (size.height * 0.49 - 114.0).clamp(150.0, 560.0);
        Self { left, right, editor, gap }
    }
}

/// How big everything in the window may be, in percent.
pub(crate) const SCALES: [u32; 4] = [100, 110, 125, 150];
/// The window must hold so much, or its panels lose their buttons.
const SMALLEST: Size = Size::new(960.0, 620.0);

/// The scale of a window of that size, in points of the system: the chosen one, or as much of it as there is room for.
pub(super) fn fitting(percent: u32, window: Size) -> f32 {
    let room = (window.width / SMALLEST.width).min(window.height / SMALLEST.height).max(1.0);
    (percent as f32 / 100.0).min((room * 100.0).floor() / 100.0)
}

#[derive(Debug, Clone, Copy)]
pub(super) enum Icon {
    Note,
    Plotter,
    Folder,
    Table,
    Photo,
    Page,
    Play,
    Find,
    Pen,
}

impl Icon {
    pub fn view<M: 'static>(self, side: f32) -> Element<'static, M> {
        canvas::Canvas::new(self).width(side).height(side).into()
    }
}

// The same 24-point stroke grid on every platform, independent of installed fonts.
impl<M> Program<M> for Icon {
    type State = (Cell<Option<(u8, Color)>>, Cache);

    fn draw(
        &self,
        state: &Self::State,
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        let ink = theme.palette().primary;
        let key = Some((*self as u8, ink));
        if state.0.replace(key) != key {
            state.1.clear();
        }
        vec![state.1.draw(renderer, bounds.size(), |frame| {
            frame.scale(bounds.width / 24.0);
            let path = Path::new(|b| {
                let p = Point::new;
                match self {
                    Self::Note => {
                        b.rounded_rectangle(p(5., 3.), Size::new(16., 18.), 3.0.into());
                        for y in [7., 12., 17.] {
                            b.move_to(p(3., y));
                            b.line_to(p(7., y));
                        }
                        b.move_to(p(11., 8.));
                        b.line_to(p(17., 8.));
                        b.move_to(p(11., 12.));
                        b.line_to(p(15., 12.));
                    }
                    Self::Plotter => {
                        b.rounded_rectangle(p(2., 5.), Size::new(20., 10.), 2.0.into());
                        b.move_to(p(2., 9.));
                        b.line_to(p(22., 9.));
                        b.rectangle(p(9., 7.), Size::new(5., 5.));
                        b.move_to(p(11.5, 12.));
                        b.line_to(p(11.5, 15.));
                        b.move_to(p(6., 12.));
                        b.line_to(p(5., 20.));
                        b.line_to(p(19., 20.));
                        b.line_to(p(18., 12.));
                    }
                    Self::Folder => {
                        b.move_to(p(2., 19.));
                        b.line_to(p(2., 5.));
                        b.line_to(p(9., 5.));
                        b.line_to(p(11., 7.));
                        b.line_to(p(20., 7.));
                        b.line_to(p(20., 11.));
                        b.move_to(p(2., 19.));
                        b.line_to(p(5., 11.));
                        b.line_to(p(22., 11.));
                        b.line_to(p(19., 19.));
                        b.close();
                    }
                    Self::Table => {
                        b.rounded_rectangle(p(3., 4.), Size::new(18., 16.), 2.0.into());
                        for y in [9., 14.5] {
                            b.move_to(p(3., y));
                            b.line_to(p(21., y));
                        }
                        b.move_to(p(10., 9.));
                        b.line_to(p(10., 20.));
                    }
                    Self::Photo => {
                        b.rounded_rectangle(p(3., 4.), Size::new(18., 16.), 2.0.into());
                        b.circle(p(8., 9.), 1.5);
                        b.move_to(p(5., 19.));
                        b.line_to(p(15., 10.));
                        b.line_to(p(21., 16.));
                    }
                    Self::Find => {
                        b.circle(p(10.5, 10.5), 6.5);
                        b.move_to(p(15.5, 15.5));
                        b.line_to(p(20.5, 20.5));
                    }
                    Self::Pen => {
                        b.move_to(p(4., 20.));
                        b.line_to(p(5.2, 15.2));
                        b.line_to(p(16.5, 3.9));
                        b.line_to(p(20.1, 7.5));
                        b.line_to(p(8.8, 18.8));
                        b.close();
                        b.move_to(p(13.6, 6.8));
                        b.line_to(p(17.2, 10.4));
                        b.move_to(p(13., 20.));
                        b.line_to(p(20., 20.));
                    }
                    Self::Page => {
                        b.move_to(p(5., 21.));
                        b.line_to(p(5., 3.));
                        b.line_to(p(14., 3.));
                        b.line_to(p(19., 8.));
                        b.line_to(p(19., 21.));
                        b.close();
                        b.move_to(p(14., 3.));
                        b.line_to(p(14., 8.));
                        b.line_to(p(19., 8.));
                        for y in [12., 16.] {
                            b.move_to(p(9., y));
                            b.line_to(p(15., y));
                        }
                    }
                    Self::Play => {
                        b.circle(p(12., 12.), 9.);
                        b.move_to(p(10., 8.));
                        b.line_to(p(16., 12.));
                        b.line_to(p(10., 16.));
                        b.close();
                    }
                }
            });
            frame.stroke(
                &path,
                Stroke::default()
                    .with_width(1.75)
                    .with_color(ink)
                    .with_line_cap(canvas::LineCap::Round)
                    .with_line_join(canvas::LineJoin::Round),
            );
        })]
    }
}

/// A single ink flourish on an empty page or the progress of a job.
/// The canvas asks for frames only while its value is changing.
#[derive(Debug, Clone, Copy)]
pub(super) enum Motion {
    Ink,
    Progress(u64, f32),
}

#[derive(Default)]
pub(super) struct Tween {
    started: Option<Instant>,
    from: f32,
    to: f32,
    shown: f32,
    job: Option<u64>,
}

impl Tween {
    fn advance(&mut self, motion: Motion, now: Instant) -> bool {
        let (job, to, duration) = match motion {
            Motion::Ink => (None, 1.0, 0.52),
            Motion::Progress(id, value) => (Some(id), value.clamp(0.0, 1.0), 0.17),
        };
        if self.job != job || self.to != to {
            let jump = self.job != job || to < self.shown;
            self.job = job;
            self.from = if jump { to } else { self.shown };
            self.to = to;
            self.started = Some(now);
        }
        let Some(start) = self.started else { return false };
        let t = (now.saturating_duration_since(start).as_secs_f32() / duration).min(1.0);
        self.shown = self.to + (self.from - self.to) * (1.0 - t).powi(3);
        if t >= 1.0 || self.from == self.to {
            self.started = None;
        }
        self.started.is_some()
    }
}

impl Program<Message> for Motion {
    type State = Tween;

    fn update(&self, state: &mut Tween, event: &Event, _: Rectangle, _: mouse::Cursor) -> Option<Action<Message>> {
        let Event::Window(window::Event::RedrawRequested(now)) = event else { return None };
        state.advance(*self, *now).then(|| Action::request_redraw_at(*now + Duration::from_millis(33)))
    }

    fn draw(&self, state: &Tween, renderer: &Renderer, theme: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let ink = theme.palette().primary;
        match self {
            Self::Progress(..) => {
                let radius = bounds.height * 0.5;
                frame.fill(&Path::rounded_rectangle(Point::ORIGIN, bounds.size(), radius.into()), ink.scale_alpha(0.14));
                if state.shown > 0.0 {
                    let size = Size::new(bounds.width * state.shown, bounds.height);
                    frame.fill(&Path::rounded_rectangle(Point::ORIGIN, size, radius.min(size.width / 2.0).into()), ink);
                }
            }
            Self::Ink => {
                // A short cursive stroke and a fountain pen, in the colour of the actual ink.
                let pen = crate::look::INK;
                let point = |t: f32| {
                    Point::new(6.0 + 84.0 * t + 9.0 * (t * 18.85).sin(), 43.0 - 8.0 * t + 9.0 * (t * 18.85).cos() * (1.0 - t))
                };
                let last = (state.shown * 96.0).round() as u32;
                let trail = Path::new(|b| {
                    b.move_to(point(0.0));
                    for n in 1..=last {
                        b.line_to(point(n as f32 / 96.0));
                    }
                });
                frame.stroke(&trail, Stroke::default().with_width(2.4).with_color(pen).with_line_cap(canvas::LineCap::Round));
                frame.translate(point(last as f32 / 96.0) - Point::ORIGIN);
                frame.rotate(0.64);
                let nib = Path::new(|b| {
                    b.move_to(Point::ORIGIN);
                    b.line_to(Point::new(-6., -14.));
                    b.line_to(Point::new(6., -14.));
                    b.close();
                });
                frame.fill(&nib, pen);
                frame.fill(
                    &Path::rounded_rectangle(Point::new(-6., -38.), Size::new(12., 23.), 3.0.into()),
                    iced::color!(0x3863db),
                );
                frame.fill_rectangle(Point::new(-6., -20.), Size::new(12., 3.), iced::color!(0x92b6ff));
                frame.fill(&Path::circle(Point::new(0., -9.), 1.5), Color::WHITE);
            }
        }
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_sheet_draws_the_pen_once_then_stops() {
        let mut tween = Tween::default();
        let now = Instant::now();
        assert!(tween.advance(Motion::Ink, now));
        assert!(!tween.advance(Motion::Ink, now + Duration::from_secs(1)));
        assert_eq!(tween.shown, 1.0);
        assert!(!tween.advance(Motion::Ink, now + Duration::from_secs(5)));
    }

    #[test]
    fn progress_retargets_and_does_not_carry_over_to_the_next_sheet() {
        let mut tween = Tween::default();
        let now = Instant::now();
        let after = |ms| now + Duration::from_millis(ms);
        assert!(!tween.advance(Motion::Progress(5, 0.2), now));
        assert!(tween.advance(Motion::Progress(5, 0.6), after(50)));
        assert!(tween.advance(Motion::Progress(5, 0.6), after(115)));
        let shown = tween.shown;
        assert!(shown > 0.2 && shown < 0.6);
        assert!(tween.advance(Motion::Progress(5, 0.9), after(120)));
        assert!((tween.shown - shown).abs() < f32::EPSILON);
        assert!(!tween.advance(Motion::Progress(5, 0.9), after(400)));
        assert!(!tween.advance(Motion::Progress(6, 0.0), after(401)));
        assert_eq!(tween.shown, 0.0);
    }

    #[test]
    fn both_panels_and_the_preview_fit_laptop_and_desktop_windows() {
        for (w, h) in [(960., 600.), (1024., 700.), (1280., 840.), (1920., 1080.)] {
            let layout = Layout::new(Size::new(w, h));
            let paper = w - layout.left - layout.right - 4.0 * layout.gap;
            assert!(paper >= 360.);
            assert!(layout.editor >= 150. && layout.editor + 360. < h);
        }
    }
}
