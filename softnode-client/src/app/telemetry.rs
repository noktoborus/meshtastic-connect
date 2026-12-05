use super::color_generator::ColorGenerator;
use chrono::{DateTime, NaiveTime, TimeDelta, Utc};
use egui::{Align2, Color32, RichText, Style, TextStyle};
use egui_plot::{HLine, Line, PlotItem, PlotUi, Points, Text};
use std::{sync::Arc, time::Duration};

use crate::app::{
    data::{NodeTelemetry, TelemetryValue, TelemetryVariant},
    telemetry_formatter::TelemetryFormatter,
};

#[derive(Default, serde::Deserialize, serde::Serialize)]
pub struct Telemetry {}

#[expect(
    clippy::too_many_arguments,
    reason = "The plot supplies layout, series, and unit settings."
)]
fn plot_value(
    text_style: TextStyle,
    style: &Arc<Style>,
    name: &str,
    color: Color32,
    plot_ui: &mut PlotUi<'_>,
    value: &TelemetryValue,
    anchor: Align2,
    basetime: DateTime<Utc>,
    telemetry_formatter: &TelemetryFormatter,
    telemetry_variant: TelemetryVariant,
) {
    let point = [
        ((value.timestamp.timestamp() - basetime.timestamp()) / 60) as f64,
        telemetry_formatter.value(value.value, telemetry_variant),
    ];

    let title = telemetry_formatter.format(value.value, telemetry_variant);

    let text_widget = RichText::new(title)
        .text_style(text_style)
        .background_color(style.visuals.extreme_bg_color.gamma_multiply(0.5));
    let text = Text::new(name, point.into(), text_widget)
        .color(color)
        .anchor(anchor);

    plot_ui.text(text);
}

impl Telemetry {
    fn base_datetime(&self, start_time: DateTime<Utc>) -> DateTime<Utc> {
        let base_datetime = start_time
            .date_naive()
            .and_time(NaiveTime::from_hms_opt(0, 0, 0).unwrap());
        DateTime::<Utc>::from_naive_utc_and_offset(base_datetime, Utc)
    }

    const SECS_PER_MIN: f64 = 60.0;
    const MINS_PER_DAY: f64 = 24.0 * 60.0;
    const MINS_PER_H: f64 = 60.0;

    fn x_grid(input: egui_plot::GridInput) -> Vec<egui_plot::GridMark> {
        let mut marks = vec![];

        let (min, max) = input.bounds;
        let min = min.floor() as usize;
        let max = max.ceil() as usize;

        for i in min..=max {
            let step_size = if i % Self::MINS_PER_DAY as usize == 0 {
                Self::MINS_PER_DAY
            } else if i % Self::MINS_PER_H as usize == 0 {
                Self::MINS_PER_H
            } else if i % 5 == 0 {
                5.0
            } else {
                continue;
            };

            marks.push(egui_plot::GridMark {
                value: i as f64,
                step_size,
            });
        }

        marks
    }

    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        start_time: DateTime<Utc>,
        telemetry: Vec<(String, TelemetryVariant, &NodeTelemetry)>,
        telemetry_formatter: &TelemetryFormatter,
    ) {
        let mut color_generator: ColorGenerator = Default::default();
        let basetime = self.base_datetime(start_time);
        let tf = TimeFormatter::new(basetime);
        let lf = LabelFormatter::new(basetime);

        let x_axes = vec![
            egui_plot::AxisHints::new_x()
                .formatter(|a, b| tf.format(a, b))
                .placement(egui_plot::VPlacement::Top),
            egui_plot::AxisHints::new_x().formatter(|a, b| tf.format(a, b)),
        ];

        let legend = egui_plot::Legend::default()
            .position(egui_plot::Corner::LeftTop)
            .follow_insertion_order(true);

        let legend_plot = egui_plot::Plot::new("telemetry_plot")
            .legend(legend)
            .custom_x_axes(x_axes)
            .x_grid_spacer(Self::x_grid)
            .label_formatter(|hover| {
                let (name, point) = match *hover {
                    egui_plot::HoverPosition::NearDataPoint {
                        plot_name,
                        position,
                        ..
                    } => (plot_name, position),
                    egui_plot::HoverPosition::Elsewhere { position } => ("", position),
                };
                Some(lf.format(name, &point))
            });

        let style = ui.style().clone();
        legend_plot.show(ui, |plot_ui| {
            for (title, telemetry_variant, node_telemetry) in telemetry.iter() {
                let mut min_value: Option<TelemetryValue> = None;
                let mut max_value: Option<TelemetryValue> = None;
                let mut point_groups: Vec<Vec<[f64; 2]>> = Vec::new();
                let mut c: Vec<[f64; 2]> = Vec::new();

                let mut last_timestamp = node_telemetry.values.first().map(|v| v.timestamp);
                for v in node_telemetry.values.iter() {
                    if let Some(last_timestamp) = last_timestamp
                        && v.timestamp - last_timestamp > TimeDelta::hours(2)
                    {
                        point_groups.push(c);
                        c = Vec::new();
                    }
                    last_timestamp = Some(v.timestamp);

                    if min_value.as_ref().is_none_or(|min| min.value > v.value) {
                        min_value = Some(v.clone());
                    }
                    if max_value.as_ref().is_none_or(|max| max.value < v.value) {
                        max_value = Some(v.clone());
                    }
                    c.push([
                        ((v.timestamp.timestamp() - basetime.timestamp()) / 60) as f64,
                        telemetry_formatter.value(v.value, *telemetry_variant),
                    ]);
                }
                point_groups.push(c);

                let color = color_generator.next_color();
                for points in point_groups {
                    if min_value != max_value
                        && let Some(min_value) = &min_value
                    {
                        plot_ui.hline(
                            HLine::new(
                                title,
                                telemetry_formatter.value(min_value.value, *telemetry_variant),
                            )
                            .color(color)
                            .width(0.5),
                        );
                        plot_value(
                            TextStyle::Small,
                            &style,
                            title,
                            color,
                            plot_ui,
                            min_value,
                            Align2::CENTER_TOP,
                            basetime,
                            telemetry_formatter,
                            *telemetry_variant,
                        );
                    }

                    if let Some(max_value) = &max_value {
                        plot_ui.hline(
                            HLine::new(
                                title,
                                telemetry_formatter.value(max_value.value, *telemetry_variant),
                            )
                            .color(color)
                            .width(0.5),
                        );
                        plot_value(
                            TextStyle::Small,
                            &style,
                            title,
                            color,
                            plot_ui,
                            max_value,
                            Align2::CENTER_BOTTOM,
                            basetime,
                            telemetry_formatter,
                            *telemetry_variant,
                        );
                    }
                    let plot_points = Points::new(title, points.clone()).radius(4.0).color(color);
                    let id = PlotItem::id(&plot_points);
                    plot_ui.points(plot_points);
                    plot_ui.line(Line::new(title, points).id(id).color(color).width(3.0));
                }

                if let Some(first_value) = node_telemetry.values.first()
                    && Some(first_value.value) != node_telemetry.values.last().map(|v| v.value)
                {
                    plot_value(
                        TextStyle::Body,
                        &style,
                        title,
                        color,
                        plot_ui,
                        first_value,
                        Align2::RIGHT_CENTER,
                        basetime,
                        telemetry_formatter,
                        *telemetry_variant,
                    );
                }

                if node_telemetry.values.len() > 1 {
                    for min_peaks_value in node_telemetry.min_peaks.iter() {
                        plot_value(
                            TextStyle::Body,
                            &style,
                            title,
                            color,
                            plot_ui,
                            min_peaks_value,
                            Align2::CENTER_BOTTOM,
                            basetime,
                            telemetry_formatter,
                            *telemetry_variant,
                        );
                    }
                    for max_peaks_value in node_telemetry.max_peaks.iter() {
                        plot_value(
                            TextStyle::Body,
                            &style,
                            title,
                            color,
                            plot_ui,
                            max_peaks_value,
                            Align2::CENTER_TOP,
                            basetime,
                            telemetry_formatter,
                            *telemetry_variant,
                        );
                    }
                }
                if let Some(last_value) = node_telemetry.values.last() {
                    plot_value(
                        TextStyle::Body,
                        &style,
                        title,
                        color,
                        plot_ui,
                        last_value,
                        Align2::LEFT_CENTER,
                        basetime,
                        telemetry_formatter,
                        *telemetry_variant,
                    );
                }
            }
        });
    }
}

struct LabelFormatter {
    start_time: DateTime<Utc>,
}

impl LabelFormatter {
    pub fn new(start_time: DateTime<Utc>) -> Self {
        Self { start_time }
    }

    fn format(&self, s: &str, point: &egui_plot::PlotPoint) -> String {
        let seconds = point.x * Telemetry::SECS_PER_MIN;
        let datetime = self.start_time + Duration::from_secs(seconds as u64);
        let str_datetime = datetime.format("%d/%m/%Y %H:%M");

        if s.is_empty() {
            format!("{:.2}\n{}", point.y, str_datetime)
        } else {
            format!("{:.2}\n{}\n{}", point.y, s, str_datetime)
        }
    }
}

struct TimeFormatter {
    start_time: DateTime<Utc>,
}

impl TimeFormatter {
    pub fn new(start_time: DateTime<Utc>) -> Self {
        Self { start_time }
    }

    pub fn format(
        &self,
        mark: egui_plot::GridMark,
        _range: &std::ops::RangeInclusive<f64>,
    ) -> String {
        fn hour(x: f64) -> f64 {
            (x.rem_euclid(Telemetry::MINS_PER_DAY) / Telemetry::MINS_PER_H).floor()
        }

        fn minute(x: f64) -> f64 {
            x.rem_euclid(Telemetry::MINS_PER_H).floor()
        }

        let minutes = mark.value;
        if is_approx_integer(minutes / Telemetry::MINS_PER_DAY) {
            let seconds = minutes * Telemetry::SECS_PER_MIN;
            let datetime = self.start_time + Duration::from_secs(seconds as u64);

            format!("{}", datetime.format("%d/%m/%Y"))
        } else {
            format!("{h}:{m:02}", h = hour(minutes), m = minute(minutes))
        }
    }
}

fn is_approx_integer(val: f64) -> bool {
    val.fract().abs() < 1e-6
}
