#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimeClockMode {
    H24,
    H12,
}

impl TimeClockMode {
    pub fn from_bool(use_24h: bool) -> Self {
        if use_24h { Self::H24 } else { Self::H12 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Meridiem {
    Am,
    Pm,
}

impl Meridiem {
    pub fn toggle(self) -> Self {
        match self {
            Self::Am => Self::Pm,
            Self::Pm => Self::Am,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Am => "AM",
            Self::Pm => "PM",
        }
    }

    pub fn from_24h(hour_24: u8) -> (u8, Self) {
        let h = hour_24 % 24;
        let meridiem = if h < 12 { Self::Am } else { Self::Pm };
        let h12 = match h % 12 {
            0 => 12,
            v => v,
        };
        (h12, meridiem)
    }

    pub fn to_24h(hour_12: u8, meridiem: Self) -> u8 {
        let h = hour_12.clamp(1, 12);
        match (h, meridiem) {
            (12, Self::Am) => 0,
            (12, Self::Pm) => 12,
            (v, Self::Am) => v,
            (v, Self::Pm) => v + 12,
        }
    }

    pub fn flip_hour_24(hour_24: u8) -> u8 {
        let (h12, mer) = Self::from_24h(hour_24);
        Self::to_24h(h12, mer.toggle())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DurationUnit {
    Seconds,
    Minutes,
}

impl DurationUnit {
    pub fn toggle(self) -> Self {
        match self {
            Self::Seconds => Self::Minutes,
            Self::Minutes => Self::Seconds,
        }
    }

    pub fn suffix_key(self) -> &'static str {
        match self {
            Self::Seconds => "common.seconds_short",
            Self::Minutes => "common.minutes_short",
        }
    }

    pub fn step_amount(self) -> u32 {
        match self {
            Self::Seconds => 5,
            Self::Minutes => 1,
        }
    }

    pub fn display_value(self, total_secs: u32) -> u32 {
        match self {
            Self::Seconds => total_secs,
            Self::Minutes => total_secs / 60,
        }
    }

    pub fn to_seconds(self, display_val: u32) -> u32 {
        match self {
            Self::Seconds => display_val,
            Self::Minutes => display_val.saturating_mul(60),
        }
    }

    pub fn max_display(self, max_secs: u32) -> u32 {
        match self {
            Self::Seconds => max_secs,
            Self::Minutes => max_secs / 60,
        }
    }

    pub fn min_display(self, min_secs: u32) -> u32 {
        match self {
            Self::Seconds => min_secs,
            Self::Minutes => min_secs.div_ceil(60),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum LiveClamp<T> {
    Incomplete,
    Valid(T),
    Clamped { value: T, rewritten: String },
}

pub fn format_hour_for_input(hour_24: u8, mode: TimeClockMode) -> String {
    match mode {
        TimeClockMode::H24 => format!("{:02}", hour_24 % 24),
        TimeClockMode::H12 => {
            let (h12, _) = Meridiem::from_24h(hour_24);
            format!("{h12:02}")
        }
    }
}

pub fn clamp_hour_live(text: &str, mode: TimeClockMode, current_hour_24: u8) -> LiveClamp<u8> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return LiveClamp::Incomplete;
    }
    let Ok(parsed) = trimmed.parse::<u32>() else {
        return LiveClamp::Incomplete;
    };
    match mode {
        TimeClockMode::H24 => {
            if parsed > 23 {
                LiveClamp::Clamped {
                    value: 23,
                    rewritten: String::from("23"),
                }
            } else {
                LiveClamp::Valid(parsed as u8)
            }
        }
        TimeClockMode::H12 => {
            let (_, mer) = Meridiem::from_24h(current_hour_24);
            if parsed == 0 {
                LiveClamp::Incomplete
            } else if parsed > 12 {
                LiveClamp::Clamped {
                    value: Meridiem::to_24h(12, mer),
                    rewritten: String::from("12"),
                }
            } else {
                LiveClamp::Valid(Meridiem::to_24h(parsed as u8, mer))
            }
        }
    }
}

pub fn commit_hour(text: &str, mode: TimeClockMode, current_hour_24: u8) -> (u8, String) {
    let trimmed = text.trim();
    let (_, mer) = Meridiem::from_24h(current_hour_24);
    match mode {
        TimeClockMode::H24 => {
            let h = trimmed
                .parse::<u32>()
                .unwrap_or(current_hour_24 as u32)
                .min(23) as u8;
            (h, format!("{h:02}"))
        }
        TimeClockMode::H12 => {
            let h12 = match trimmed.parse::<u32>() {
                Ok(0) => 12,
                Ok(v) => v.min(12) as u8,
                Err(_) => Meridiem::from_24h(current_hour_24).0,
            };
            let h24 = Meridiem::to_24h(h12, mer);
            (h24, format!("{h12:02}"))
        }
    }
}

pub fn clamp_uint_live(text: &str, min: u32, max: u32) -> LiveClamp<u32> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return LiveClamp::Incomplete;
    }
    let Ok(parsed) = trimmed.parse::<u32>() else {
        if trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return LiveClamp::Clamped {
                value: max,
                rewritten: max.to_string(),
            };
        }
        return LiveClamp::Incomplete;
    };
    if parsed > max {
        LiveClamp::Clamped {
            value: max,
            rewritten: max.to_string(),
        }
    } else if parsed < min {
        LiveClamp::Incomplete
    } else {
        LiveClamp::Valid(parsed)
    }
}

pub fn clamp_int_live(text: &str, min: i32, max: i32) -> LiveClamp<i32> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed == "-" {
        return LiveClamp::Incomplete;
    }
    let Ok(parsed) = trimmed.parse::<i32>() else {
        if let Some(rest) = trimmed.strip_prefix('-')
            && rest.bytes().all(|b| b.is_ascii_digit())
            && !rest.is_empty()
        {
            return LiveClamp::Clamped {
                value: min,
                rewritten: min.to_string(),
            };
        }
        if trimmed.bytes().all(|b| b.is_ascii_digit()) {
            return LiveClamp::Clamped {
                value: max,
                rewritten: max.to_string(),
            };
        }
        return LiveClamp::Incomplete;
    };
    if parsed > max {
        LiveClamp::Clamped {
            value: max,
            rewritten: max.to_string(),
        }
    } else if parsed < min {
        LiveClamp::Clamped {
            value: min,
            rewritten: min.to_string(),
        }
    } else {
        LiveClamp::Valid(parsed)
    }
}

pub fn clamp_float_live(text: &str, min: f64, max: f64) -> LiveClamp<f64> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed == "-" || trimmed == "." || trimmed == "-." {
        return LiveClamp::Incomplete;
    }
    let Ok(parsed) = trimmed.parse::<f64>() else {
        return LiveClamp::Incomplete;
    };
    if !parsed.is_finite() {
        return LiveClamp::Incomplete;
    }
    if parsed > max {
        LiveClamp::Clamped {
            value: max,
            rewritten: format!("{max:.2}"),
        }
    } else if parsed < min {
        LiveClamp::Clamped {
            value: min,
            rewritten: format!("{min:.2}"),
        }
    } else {
        LiveClamp::Valid(parsed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meridiem_round_trips_all_24_hours() {
        for h24 in 0u8..24 {
            let (h12, mer) = Meridiem::from_24h(h24);
            assert!((1..=12).contains(&h12));
            assert_eq!(Meridiem::to_24h(h12, mer), h24);
        }
        assert_eq!(Meridiem::from_24h(0), (12, Meridiem::Am));
        assert_eq!(Meridiem::from_24h(12), (12, Meridiem::Pm));
        assert_eq!(Meridiem::flip_hour_24(0), 12);
        assert_eq!(Meridiem::flip_hour_24(12), 0);
        assert_eq!(Meridiem::flip_hour_24(7), 19);
        assert_eq!(Meridiem::flip_hour_24(19), 7);
    }

    #[test]
    fn hour_12_live_clamp_handles_edge_cases() {
        assert_eq!(
            clamp_hour_live("0", TimeClockMode::H12, 15),
            LiveClamp::Incomplete
        );
        assert_eq!(
            clamp_hour_live("07", TimeClockMode::H12, 15),
            LiveClamp::Valid(19)
        );
        assert_eq!(
            clamp_hour_live("13", TimeClockMode::H12, 15),
            LiveClamp::Clamped {
                value: 12,
                rewritten: "12".into()
            }
        );
        assert_eq!(
            clamp_hour_live("13", TimeClockMode::H12, 7),
            LiveClamp::Clamped {
                value: 0,
                rewritten: "12".into()
            }
        );
        assert_eq!(
            commit_hour("0", TimeClockMode::H12, 0),
            (0, "12".into())
        );
        assert_eq!(
            commit_hour("0", TimeClockMode::H12, 14),
            (12, "12".into())
        );
    }

    #[test]
    fn uint_int_float_clamp_immediately() {
        assert_eq!(
            clamp_uint_live("99", 0, 59),
            LiveClamp::Clamped {
                value: 59,
                rewritten: "59".into()
            }
        );
        assert_eq!(
            clamp_uint_live("999999999999999999999", 0, 59),
            LiveClamp::Clamped {
                value: 59,
                rewritten: "59".into()
            }
        );
        assert_eq!(clamp_uint_live("0", 1, 60), LiveClamp::Incomplete);
        assert_eq!(clamp_int_live("-", -120, 120), LiveClamp::Incomplete);
        assert_eq!(
            clamp_int_live("-200", -120, 120),
            LiveClamp::Clamped {
                value: -120,
                rewritten: "-120".into()
            }
        );
        assert_eq!(
            clamp_float_live("95.5", -90.0, 90.0),
            LiveClamp::Clamped {
                value: 90.0,
                rewritten: "90.00".into()
            }
        );
    }

    #[test]
    fn duration_unit_conversion_respects_bounds() {
        let u = DurationUnit::Minutes;
        assert_eq!(u.display_value(120), 2);
        assert_eq!(u.to_seconds(3), 180);
        assert_eq!(u.max_display(300), 5);
        assert_eq!(u.min_display(1), 1);
    }
}
