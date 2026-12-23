//! Photonic linear-optical netlist format (RFC-0009, milestone 1).
//!
//! This is a data format and validator only: no hardware execution and no
//! physical claim. The format describes optical modes and components so a
//! simulator or vendor tool can consume it.

pub mod dual_rail;
pub mod fock;

/// How a photon detector reports.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectKind {
    Threshold,
    Number,
}

/// Homodyne measurement axis.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Axis {
    X,
    P,
}

/// One optical component.
#[derive(Debug, Clone, PartialEq)]
pub enum Component {
    Source {
        mode: usize,
    },
    Phase {
        mode: usize,
        angle: f64,
    },
    Beamsplitter {
        first: usize,
        second: usize,
        theta: f64,
    },
    Squeeze {
        mode: usize,
        magnitude: f64,
    },
    Detect {
        mode: usize,
        kind: DetectKind,
    },
    Homodyne {
        mode: usize,
        axis: Axis,
    },
    /// A named sub-circuit (for example a probabilistic CNOT) with its
    /// success probability and the qubits it acts on.
    Gadget {
        name: String,
        qubits: Vec<usize>,
        success: f64,
        body: Vec<Component>,
    },
}

/// A parsed netlist.
#[derive(Debug, Clone, PartialEq)]
pub struct Netlist {
    pub version: String,
    pub modes: usize,
    pub components: Vec<Component>,
}

/// A parse or validation error, with a 1-based source line when known.
#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl ParseError {
    fn new(line: usize, message: impl Into<String>) -> Self {
        Self {
            line,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line == 0 {
            write!(f, "{}", self.message)
        } else {
            write!(f, "line {}: {}", self.line, self.message)
        }
    }
}

impl std::error::Error for ParseError {}

pub const VERSION: &str = "0.1";

/// Parse and validate a netlist.
pub fn parse_and_validate(source: &str) -> Result<Netlist, ParseError> {
    let netlist = parse(source)?;
    validate(&netlist)?;
    Ok(netlist)
}

/// Parse netlist text. Validation of mode ranges and probabilities is done by
/// [`validate`] (called by [`parse_and_validate`]).
pub fn parse(source: &str) -> Result<Netlist, ParseError> {
    let mut version: Option<String> = None;
    let mut modes: Option<usize> = None;
    let mut components: Vec<Component> = Vec::new();
    let mut gadget: Option<(String, Vec<usize>, f64, usize, Vec<Component>)> = None;

    for (index, raw) in source.lines().enumerate() {
        let line = index + 1;
        let text = raw.trim();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let parts: Vec<&str> = text.split_whitespace().collect();
        match parts[0] {
            "photonic" => {
                if parts.len() != 2 {
                    return Err(ParseError::new(line, "expected `photonic <version>`"));
                }
                if version.is_some() {
                    return Err(ParseError::new(line, "duplicate `photonic` header"));
                }
                version = Some(parts[1].to_string());
            }
            "modes" => {
                if parts.len() != 2 {
                    return Err(ParseError::new(line, "expected `modes <count>`"));
                }
                if modes.is_some() {
                    return Err(ParseError::new(line, "duplicate `modes` declaration"));
                }
                modes = Some(parse_usize(parts[1], line, "mode count")?);
            }
            "gadget" => {
                if gadget.is_some() {
                    return Err(ParseError::new(line, "nested gadget blocks are not supported"));
                }
                gadget = Some(parse_gadget_header(&parts, line)?);
            }
            "end" => {
                let Some((name, qubits, success, _, body)) = gadget.take() else {
                    return Err(ParseError::new(line, "`end` without an open gadget"));
                };
                components.push(Component::Gadget {
                    name,
                    qubits,
                    success,
                    body,
                });
            }
            _ => {
                let component = parse_component(&parts, line)?;
                match &mut gadget {
                    Some((_, _, _, _, body)) => body.push(component),
                    None => components.push(component),
                }
            }
        }
    }

    if gadget.is_some() {
        return Err(ParseError::new(0, "unterminated gadget block (missing `end`)"));
    }
    let version = version.ok_or_else(|| ParseError::new(0, "missing `photonic <version>` header"))?;
    let modes = modes.ok_or_else(|| ParseError::new(0, "missing `modes <count>` declaration"))?;
    Ok(Netlist {
        version,
        modes,
        components,
    })
}

fn parse_usize(text: &str, line: usize, what: &str) -> Result<usize, ParseError> {
    text.parse::<usize>()
        .map_err(|_| ParseError::new(line, format!("invalid {}: `{}`", what, text)))
}

fn parse_f64(text: &str, line: usize, what: &str) -> Result<f64, ParseError> {
    let value = text
        .parse::<f64>()
        .map_err(|_| ParseError::new(line, format!("invalid {}: `{}`", what, text)))?;
    if !value.is_finite() {
        return Err(ParseError::new(line, format!("{} must be finite", what)));
    }
    Ok(value)
}

fn parse_gadget_header(
    parts: &[&str],
    line: usize,
) -> Result<(String, Vec<usize>, f64, usize, Vec<Component>), ParseError> {
    if parts.len() < 4 {
        return Err(ParseError::new(
            line,
            "expected `gadget <name> <qubits...> success <probability>`",
        ));
    }
    let name = parts[1].to_string();
    let mut qubits = Vec::new();
    let mut index = 2;
    while index < parts.len() && parts[index] != "success" {
        qubits.push(parse_usize(parts[index], line, "gadget qubit")?);
        index += 1;
    }
    if index + 1 >= parts.len() || parts[index] != "success" {
        return Err(ParseError::new(
            line,
            "gadget header must end with `success <probability>`",
        ));
    }
    let success = parse_f64(parts[index + 1], line, "success probability")?;
    Ok((name, qubits, success, line, Vec::new()))
}

fn parse_component(parts: &[&str], line: usize) -> Result<Component, ParseError> {
    let component = match parts[0] {
        "source" => {
            if parts.len() != 2 {
                return Err(ParseError::new(line, "expected `source <mode>`"));
            }
            Component::Source {
                mode: parse_usize(parts[1], line, "mode")?,
            }
        }
        "phase" => {
            if parts.len() != 3 {
                return Err(ParseError::new(line, "expected `phase <mode> <angle>`"));
            }
            Component::Phase {
                mode: parse_usize(parts[1], line, "mode")?,
                angle: parse_f64(parts[2], line, "phase angle")?,
            }
        }
        "beamsplitter" => {
            if parts.len() != 4 {
                return Err(ParseError::new(
                    line,
                    "expected `beamsplitter <mode1> <mode2> <theta>`",
                ));
            }
            Component::Beamsplitter {
                first: parse_usize(parts[1], line, "mode")?,
                second: parse_usize(parts[2], line, "mode")?,
                theta: parse_f64(parts[3], line, "beam splitter angle")?,
            }
        }
        "squeeze" => {
            if parts.len() != 3 {
                return Err(ParseError::new(line, "expected `squeeze <mode> <r>`"));
            }
            Component::Squeeze {
                mode: parse_usize(parts[1], line, "mode")?,
                magnitude: parse_f64(parts[2], line, "squeezing")?,
            }
        }
        "detect" => {
            if parts.len() != 3 {
                return Err(ParseError::new(
                    line,
                    "expected `detect <mode> threshold|number`",
                ));
            }
            let kind = match parts[2] {
                "threshold" => DetectKind::Threshold,
                "number" => DetectKind::Number,
                other => {
                    return Err(ParseError::new(
                        line,
                        format!("unknown detector kind `{}`", other),
                    ))
                }
            };
            Component::Detect {
                mode: parse_usize(parts[1], line, "mode")?,
                kind,
            }
        }
        "homodyne" => {
            if parts.len() != 3 {
                return Err(ParseError::new(line, "expected `homodyne <mode> x|p`"));
            }
            let axis = match parts[2] {
                "x" => Axis::X,
                "p" => Axis::P,
                other => {
                    return Err(ParseError::new(
                        line,
                        format!("unknown homodyne axis `{}`", other),
                    ))
                }
            };
            Component::Homodyne {
                mode: parse_usize(parts[1], line, "mode")?,
                axis,
            }
        }
        other => {
            return Err(ParseError::new(
                line,
                format!("unknown directive `{}`", other),
            ))
        }
    };
    Ok(component)
}

/// Check the version, mode ranges and numeric ranges.
pub fn validate(netlist: &Netlist) -> Result<(), ParseError> {
    if netlist.version != VERSION {
        return Err(ParseError::new(
            0,
            format!(
                "unsupported netlist version `{}` (expected `{}`)",
                netlist.version, VERSION
            ),
        ));
    }
    if netlist.modes == 0 {
        return Err(ParseError::new(0, "a netlist needs at least one mode"));
    }
    validate_components(&netlist.components, netlist.modes)
}

fn validate_components(components: &[Component], modes: usize) -> Result<(), ParseError> {
    let check_mode = |mode: usize, what: &str| -> Result<(), ParseError> {
        if mode >= modes {
            Err(ParseError::new(
                0,
                format!("{} {} is outside the {} declared modes", what, mode, modes),
            ))
        } else {
            Ok(())
        }
    };
    for component in components {
        match component {
            Component::Source { mode }
            | Component::Squeeze { mode, .. }
            | Component::Detect { mode, .. }
            | Component::Homodyne { mode, .. } => check_mode(*mode, "mode")?,
            Component::Phase { mode, .. } => check_mode(*mode, "mode")?,
            Component::Beamsplitter {
                first,
                second,
                theta,
            } => {
                check_mode(*first, "mode")?;
                check_mode(*second, "mode")?;
                if first == second {
                    return Err(ParseError::new(
                        0,
                        "a beam splitter needs two distinct modes",
                    ));
                }
                if !theta.is_finite() {
                    return Err(ParseError::new(0, "beam splitter angle must be finite"));
                }
            }
            Component::Gadget {
                qubits,
                success,
                body,
                ..
            } => {
                for qubit in qubits {
                    check_mode(*qubit, "gadget qubit")?;
                }
                if !(0.0..=1.0).contains(success) || !success.is_finite() {
                    return Err(ParseError::new(
                        0,
                        "gadget success probability must be in [0, 1]",
                    ));
                }
                validate_components(body, modes)?;
            }
        }
    }
    Ok(())
}

impl std::fmt::Display for Netlist {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "photonic {}", self.version)?;
        writeln!(f, "modes {}", self.modes)?;
        for component in &self.components {
            write_component(f, component, 0)?;
        }
        Ok(())
    }
}

fn write_component(
    f: &mut std::fmt::Formatter<'_>,
    component: &Component,
    indent: usize,
) -> std::fmt::Result {
    let pad = " ".repeat(indent);
    match component {
        Component::Source { mode } => writeln!(f, "{}source {}", pad, mode)?,
        Component::Phase { mode, angle } => writeln!(f, "{}phase {} {}", pad, mode, angle)?,
        Component::Beamsplitter {
            first,
            second,
            theta,
        } => writeln!(f, "{}beamsplitter {} {} {}", pad, first, second, theta)?,
        Component::Squeeze { mode, magnitude } => {
            writeln!(f, "{}squeeze {} {}", pad, mode, magnitude)?
        }
        Component::Detect { mode, kind } => {
            let kind = match kind {
                DetectKind::Threshold => "threshold",
                DetectKind::Number => "number",
            };
            writeln!(f, "{}detect {} {}", pad, mode, kind)?
        }
        Component::Homodyne { mode, axis } => {
            let axis = match axis {
                Axis::X => "x",
                Axis::P => "p",
            };
            writeln!(f, "{}homodyne {} {}", pad, mode, axis)?
        }
        Component::Gadget {
            name,
            qubits,
            success,
            body,
        } => {
            let qubits = qubits
                .iter()
                .map(|qubit| qubit.to_string())
                .collect::<Vec<_>>()
                .join(" ");
            writeln!(f, "{}gadget {} {} success {}", pad, name, qubits, success)?;
            for inner in body {
                write_component(f, inner, indent + 2)?;
            }
            writeln!(f, "{}end", pad)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "\
photonic 0.1
modes 4
source 0
phase 0 0.785398
beamsplitter 0 1 0.5
squeeze 2 0.1
detect 0 threshold
homodyne 1 x
";

    #[test]
    fn parses_and_validates_the_rfc_example() {
        let netlist = parse_and_validate(EXAMPLE).expect("valid");
        assert_eq!(netlist.version, "0.1");
        assert_eq!(netlist.modes, 4);
        assert_eq!(netlist.components.len(), 6);
    }

    #[test]
    fn round_trips_through_display() {
        let netlist = parse_and_validate(EXAMPLE).expect("valid");
        let text = netlist.to_string();
        let again = parse_and_validate(&text).expect("re-parsed");
        assert_eq!(netlist, again);
        assert_eq!(text, again.to_string(), "display must be stable");
    }

    #[test]
    fn round_trips_a_gadget() {
        let source = "\
photonic 0.1
modes 6
gadget cnot 0 1 success 0.25
  source 4
  beamsplitter 0 4 0.5
  detect 4 threshold
end
";
        let netlist = parse_and_validate(source).expect("valid");
        let again = parse_and_validate(&netlist.to_string()).expect("re-parsed");
        assert_eq!(netlist, again);
        match &netlist.components[0] {
            Component::Gadget { name, success, body, .. } => {
                assert_eq!(name, "cnot");
                assert_eq!(*success, 0.25);
                assert_eq!(body.len(), 3);
            }
            other => panic!("expected a gadget, got {:?}", other),
        }
    }

    #[test]
    fn rejects_unknown_directive() {
        let error = parse_and_validate("photonic 0.1\nmodes 2\nfrobnicate 1\n").unwrap_err();
        assert!(error.message.contains("unknown directive"), "{}", error);
    }

    #[test]
    fn rejects_mode_out_of_range() {
        let error = parse_and_validate("photonic 0.1\nmodes 2\nsource 2\n").unwrap_err();
        assert!(error.message.contains("outside"), "{}", error);
    }

    #[test]
    fn rejects_duplicate_modes() {
        let error = parse_and_validate("photonic 0.1\nmodes 2\nmodes 4\n").unwrap_err();
        assert!(error.message.contains("duplicate"), "{}", error);
    }

    #[test]
    fn rejects_missing_header_and_modes() {
        assert!(parse_and_validate("modes 2\n").unwrap_err().message.contains("photonic"));
        assert!(parse_and_validate("photonic 0.1\n").unwrap_err().message.contains("modes"));
    }

    #[test]
    fn rejects_bad_version() {
        let error = parse_and_validate("photonic 9.9\nmodes 2\n").unwrap_err();
        assert!(error.message.contains("unsupported"), "{}", error);
    }

    #[test]
    fn rejects_same_mode_beamsplitter() {
        let error = parse_and_validate("photonic 0.1\nmodes 2\nbeamsplitter 0 0 0.5\n").unwrap_err();
        assert!(error.message.contains("distinct"), "{}", error);
    }

    #[test]
    fn rejects_unterminated_gadget() {
        let error = parse_and_validate("photonic 0.1\nmodes 2\ngadget cnot 0 1 success 0.25\n").unwrap_err();
        assert!(error.message.contains("unterminated"), "{}", error);
    }

    #[test]
    fn rejects_bad_success_probability() {
        let error = parse_and_validate(
            "photonic 0.1\nmodes 2\ngadget cnot 0 1 success 1.5\nend\n",
        )
        .unwrap_err();
        assert!(error.message.contains("[0, 1]"), "{}", error);
    }

    #[test]
    fn ignores_comments_and_blank_lines() {
        let netlist = parse_and_validate(
            "# header\nphotonic 0.1\n\nmodes 2\n# a component\nsource 1\n",
        )
        .expect("valid");
        assert_eq!(netlist.components.len(), 1);
    }
}
