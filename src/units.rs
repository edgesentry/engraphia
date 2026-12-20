//! Deterministic minimal UCUM v2.3 unit parsing, conversion, and threshold evaluation.
//!
//! Supported dimensions and units:
//! - Length: `m`, `mm`, `um`
//! - Force: `N`, `kN`
//! - Stress: `Pa`, `kPa`, `MPa`, `GPa`
//! - Angle: `rad`, `deg`
//!
//! Unit codes are case-sensitive. Unknown codes and cross-dimension conversions
//! always return an explicit error without implicit fallback.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Physical dimension supported by the minimal UCUM converter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dimension {
    Length,
    Force,
    Stress,
    Angle,
}

impl fmt::Display for Dimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length => f.write_str("length"),
            Self::Force => f.write_str("force"),
            Self::Stress => f.write_str("stress"),
            Self::Angle => f.write_str("angle"),
        }
    }
}

/// A validated UCUM v2.3 unit from the supported manufacturing subset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UcumUnit {
    Meter,
    Millimeter,
    Micrometer,
    Newton,
    Kilonewton,
    Pascal,
    Kilopascal,
    Megapascal,
    Gigapascal,
    Radian,
    Degree,
}

impl UcumUnit {
    /// Canonical UCUM code string.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Meter => "m",
            Self::Millimeter => "mm",
            Self::Micrometer => "um",
            Self::Newton => "N",
            Self::Kilonewton => "kN",
            Self::Pascal => "Pa",
            Self::Kilopascal => "kPa",
            Self::Megapascal => "MPa",
            Self::Gigapascal => "GPa",
            Self::Radian => "rad",
            Self::Degree => "deg",
        }
    }

    /// Physical dimension of this unit.
    pub const fn dimension(self) -> Dimension {
        match self {
            Self::Meter | Self::Millimeter | Self::Micrometer => Dimension::Length,
            Self::Newton | Self::Kilonewton => Dimension::Force,
            Self::Pascal | Self::Kilopascal | Self::Megapascal | Self::Gigapascal => {
                Dimension::Stress
            }
            Self::Radian | Self::Degree => Dimension::Angle,
        }
    }

    /// Multiplicative factor converting a value in this unit to the SI base unit
    /// (`m` for length, `N` for force, `Pa` for stress, `rad` for angle).
    pub const fn scale_to_si(self) -> f64 {
        match self {
            Self::Meter => 1.0,
            Self::Millimeter => 1e-3,
            Self::Micrometer => 1e-6,
            Self::Newton => 1.0,
            Self::Kilonewton => 1e3,
            Self::Pascal => 1.0,
            Self::Kilopascal => 1e3,
            Self::Megapascal => 1e6,
            Self::Gigapascal => 1e9,
            Self::Radian => 1.0,
            Self::Degree => std::f64::consts::PI / 180.0,
        }
    }
}

impl fmt::Display for UcumUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

/// Strictly parse a case-sensitive UCUM unit code from the supported subset.
pub fn parse_ucum_unit(code: &str) -> Result<UcumUnit, String> {
    match code {
        "m" => Ok(UcumUnit::Meter),
        "mm" => Ok(UcumUnit::Millimeter),
        "um" => Ok(UcumUnit::Micrometer),
        "N" => Ok(UcumUnit::Newton),
        "kN" => Ok(UcumUnit::Kilonewton),
        "Pa" => Ok(UcumUnit::Pascal),
        "kPa" => Ok(UcumUnit::Kilopascal),
        "MPa" => Ok(UcumUnit::Megapascal),
        "GPa" => Ok(UcumUnit::Gigapascal),
        "rad" => Ok(UcumUnit::Radian),
        "deg" => Ok(UcumUnit::Degree),
        other => Err(format!("unsupported or invalid UCUM unit code '{other}'")),
    }
}

/// A finite numeric quantity paired with its validated UCUM unit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Quantity {
    pub value: f64,
    pub unit: UcumUnit,
}

impl Quantity {
    pub fn new(value: f64, unit: UcumUnit) -> Result<Self, String> {
        if !value.is_finite() {
            return Err(format!("quantity value in '{}' is not finite", unit.code()));
        }
        Ok(Self { value, unit })
    }

    pub fn parse(value: f64, unit_code: &str) -> Result<Self, String> {
        let unit = parse_ucum_unit(unit_code)?;
        Self::new(value, unit)
    }

    /// Convert this quantity to another unit of the same dimension.
    pub fn convert_to(self, target: UcumUnit) -> Result<f64, String> {
        if !self.value.is_finite() {
            return Err(format!(
                "quantity value in '{}' is not finite",
                self.unit.code()
            ));
        }
        if self.unit.dimension() != target.dimension() {
            return Err(format!(
                "unit dimension mismatch: cannot convert '{}' ({}) to '{}' ({})",
                self.unit.code(),
                self.unit.dimension(),
                target.code(),
                target.dimension()
            ));
        }
        if self.unit == target {
            return Ok(self.value);
        }
        let si_value = self.value * self.unit.scale_to_si();
        let converted = si_value / target.scale_to_si();
        if !converted.is_finite() {
            return Err(format!(
                "conversion from '{}' to '{}' produced a non-finite value",
                self.unit.code(),
                target.code()
            ));
        }
        Ok(converted)
    }
}

/// Supported comparison operators for requirement thresholds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComparisonOp {
    Le,
    Lt,
    Ge,
    Gt,
    Eq,
    Range,
}

impl ComparisonOp {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Le => "le",
            Self::Lt => "lt",
            Self::Ge => "ge",
            Self::Gt => "gt",
            Self::Eq => "eq",
            Self::Range => "range",
        }
    }
}

impl fmt::Display for ComparisonOp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Parse an explicit comparison operator string.
pub fn parse_comparison_op(raw: &str) -> Result<ComparisonOp, String> {
    match raw.trim() {
        "<=" | "le" => Ok(ComparisonOp::Le),
        "<" | "lt" => Ok(ComparisonOp::Lt),
        ">=" | "ge" => Ok(ComparisonOp::Ge),
        ">" | "gt" => Ok(ComparisonOp::Gt),
        "==" | "=" | "eq" => Ok(ComparisonOp::Eq),
        "range" => Ok(ComparisonOp::Range),
        other => Err(format!("unsupported comparison operator '{other}'")),
    }
}

/// Requirement threshold paired with an explicit UCUM unit and comparison operator.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Threshold {
    Comparison {
        op: ComparisonOp,
        value: f64,
        unit: UcumUnit,
    },
    Range {
        min: Option<f64>,
        max: Option<f64>,
        unit: UcumUnit,
    },
}

impl Threshold {
    pub fn unit(self) -> UcumUnit {
        match self {
            Self::Comparison { unit, .. } | Self::Range { unit, .. } => unit,
        }
    }

    pub fn from_parts(
        operator: &str,
        value: Option<f64>,
        unit_code: &str,
        min: Option<f64>,
        max: Option<f64>,
    ) -> Result<Self, String> {
        let op = parse_comparison_op(operator)?;
        let unit = parse_ucum_unit(unit_code)?;
        match op {
            ComparisonOp::Range => {
                if min.is_none() && max.is_none() {
                    return Err("range threshold requires at least one of min or max".to_string());
                }
                if let Some(lo) = min {
                    if !lo.is_finite() {
                        return Err("range threshold min is not finite".to_string());
                    }
                }
                if let Some(hi) = max {
                    if !hi.is_finite() {
                        return Err("range threshold max is not finite".to_string());
                    }
                }
                if let (Some(lo), Some(hi)) = (min, max) {
                    if lo > hi {
                        return Err(format!(
                            "range threshold min ({lo}) exceeds max ({hi}) in '{}'",
                            unit.code()
                        ));
                    }
                }
                Ok(Self::Range { min, max, unit })
            }
            other => {
                let threshold_value = value
                    .ok_or_else(|| format!("threshold operator '{other}' requires a value"))?;
                if !threshold_value.is_finite() {
                    return Err(format!(
                        "threshold value in '{}' is not finite",
                        unit.code()
                    ));
                }
                Ok(Self::Comparison {
                    op: other,
                    value: threshold_value,
                    unit,
                })
            }
        }
    }
}

/// Evaluate a measured quantity against a threshold after strict unit normalization.
/// Returns `Ok(true)` for pass, `Ok(false)` for fail, or `Err(...)` for invalid/incompatible units.
pub fn evaluate_threshold(measured: &Quantity, threshold: &Threshold) -> Result<bool, String> {
    let actual = measured.convert_to(threshold.unit())?;
    match *threshold {
        Threshold::Comparison { op, value, unit } => {
            if !value.is_finite() {
                return Err(format!(
                    "threshold value in '{}' is not finite",
                    unit.code()
                ));
            }
            let passed = match op {
                ComparisonOp::Le => actual <= value,
                ComparisonOp::Lt => actual < value,
                ComparisonOp::Ge => actual >= value,
                ComparisonOp::Gt => actual > value,
                ComparisonOp::Eq => {
                    if value == 0.0 {
                        actual == 0.0
                    } else {
                        (actual - value).abs() <= crate::RELATIVE_TOLERANCE * value.abs()
                    }
                }
                ComparisonOp::Range => {
                    return Err("comparison threshold cannot use operator 'range'".to_string());
                }
            };
            Ok(passed)
        }
        Threshold::Range { min, max, unit } => {
            if min.is_none() && max.is_none() {
                return Err(format!(
                    "range threshold in '{}' requires at least one bound",
                    unit.code()
                ));
            }
            if let Some(lo) = min {
                if !lo.is_finite() {
                    return Err("range threshold min is not finite".to_string());
                }
            }
            if let Some(hi) = max {
                if !hi.is_finite() {
                    return Err("range threshold max is not finite".to_string());
                }
            }
            let above_min = min.is_none_or(|lo| actual >= lo);
            let below_max = max.is_none_or(|hi| actual <= hi);
            Ok(above_min && below_max)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_length_force_and_stress_within_dimension() {
        let um = Quantity::parse(140_500.0, "um").unwrap();
        let mm = um.convert_to(UcumUnit::Millimeter).unwrap();
        assert!((mm - 140.5).abs() < 1e-9);

        let m = Quantity::parse(0.0002, "m").unwrap();
        let m_to_mm = m.convert_to(UcumUnit::Millimeter).unwrap();
        assert!((m_to_mm - 0.2).abs() < 1e-12);

        let kn = Quantity::parse(2.5, "kN").unwrap();
        assert!((kn.convert_to(UcumUnit::Newton).unwrap() - 2500.0).abs() < 1e-9);

        let gpa = Quantity::parse(0.21, "GPa").unwrap();
        assert!((gpa.convert_to(UcumUnit::Megapascal).unwrap() - 210.0).abs() < 1e-9);
        assert!((gpa.convert_to(UcumUnit::Kilopascal).unwrap() - 210_000.0).abs() < 1e-6);
        assert!((gpa.convert_to(UcumUnit::Pascal).unwrap() - 210_000_000.0).abs() < 1e-3);
    }

    #[test]
    fn rejects_unknown_and_wrong_case_units() {
        assert!(parse_ucum_unit("MM").is_err());
        assert!(parse_ucum_unit("millimeter").is_err());
        assert!(parse_ucum_unit("mpa").is_err());
        assert!(parse_ucum_unit("").is_err());
    }

    #[test]
    fn rejects_cross_dimension_conversion_and_threshold() {
        let length = Quantity::parse(1.0, "mm").unwrap();
        let err = length.convert_to(UcumUnit::Megapascal).unwrap_err();
        assert!(err.contains("dimension mismatch"));

        let stress_threshold = Threshold::from_parts("le", Some(100.0), "MPa", None, None).unwrap();
        let err = evaluate_threshold(&length, &stress_threshold).unwrap_err();
        assert!(err.contains("dimension mismatch"));
    }

    #[test]
    fn evaluates_all_comparison_operators_and_range() {
        let measured = Quantity::parse(150.0, "um").unwrap(); // 0.15 mm

        assert!(evaluate_threshold(
            &measured,
            &Threshold::from_parts("<=", Some(0.15), "mm", None, None).unwrap()
        )
        .unwrap());
        assert!(!evaluate_threshold(
            &measured,
            &Threshold::from_parts("<", Some(0.15), "mm", None, None).unwrap()
        )
        .unwrap());
        assert!(evaluate_threshold(
            &measured,
            &Threshold::from_parts(">=", Some(0.15), "mm", None, None).unwrap()
        )
        .unwrap());
        assert!(!evaluate_threshold(
            &measured,
            &Threshold::from_parts(">", Some(0.15), "mm", None, None).unwrap()
        )
        .unwrap());
        assert!(evaluate_threshold(
            &measured,
            &Threshold::from_parts("==", Some(0.15), "mm", None, None).unwrap()
        )
        .unwrap());
        assert!(evaluate_threshold(
            &measured,
            &Threshold::from_parts("range", None, "mm", Some(0.10), Some(0.20)).unwrap()
        )
        .unwrap());
        assert!(!evaluate_threshold(
            &measured,
            &Threshold::from_parts("range", None, "mm", Some(0.16), Some(0.20)).unwrap()
        )
        .unwrap());
    }
}
