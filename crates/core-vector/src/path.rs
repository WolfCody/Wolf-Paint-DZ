//! Editable vector path commands and stable per-command node IDs.

use crate::{Point, VectorError};

pub const MAX_PATH_COMMANDS: usize = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(u64);

impl NodeId {
    pub fn get(self) -> u64 {
        self.0
    }

    pub(crate) const fn new(value: u64) -> Self {
        Self(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PathCommandData {
    MoveTo(Point),
    LineTo(Point),
    CubicTo {
        control1: Point,
        control2: Point,
        to: Point,
    },
    QuadraticTo {
        control: Point,
        to: Point,
    },
    Close,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PathCommand {
    id: NodeId,
    data: PathCommandData,
}

impl PathCommand {
    pub fn id(&self) -> NodeId {
        self.id
    }

    pub fn data(&self) -> PathCommandData {
        self.data
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorPath {
    commands: Vec<PathCommand>,
}

impl VectorPath {
    pub fn commands(&self) -> &[PathCommand] {
        &self.commands
    }

    pub(crate) fn build(
        data: &[PathCommandData],
        next_node_id: u64,
    ) -> Result<(Self, u64), VectorError> {
        validate_path_data(data)?;
        let count = u64::try_from(data.len()).map_err(|_| VectorError::IdExhausted)?;
        let next = next_node_id
            .checked_add(count)
            .ok_or(VectorError::IdExhausted)?;
        if next_node_id == 0 {
            return Err(VectorError::IdExhausted);
        }

        let mut commands = Vec::new();
        commands
            .try_reserve_exact(data.len())
            .map_err(|_| VectorError::AllocationFailed)?;
        for (index, command) in data.iter().copied().enumerate() {
            let offset = u64::try_from(index).map_err(|_| VectorError::IdExhausted)?;
            let id = next_node_id
                .checked_add(offset)
                .ok_or(VectorError::IdExhausted)?;
            commands.push(PathCommand {
                id: NodeId::new(id),
                data: command,
            });
        }

        Ok((Self { commands }, next))
    }

    pub(crate) fn validate(&self) -> Result<(), VectorError> {
        if self.commands.len() > MAX_PATH_COMMANDS {
            return Err(VectorError::LimitExceeded);
        }
        let mut subpath_open = false;
        for command in &self.commands {
            validate_command(command.data, &mut subpath_open)?;
        }
        if self.commands.is_empty()
            || !matches!(self.commands.first().map(|command| command.data), Some(PathCommandData::MoveTo(_)))
        {
            return Err(VectorError::InvalidPath);
        }
        Ok(())
    }
}

fn validate_path_data(data: &[PathCommandData]) -> Result<(), VectorError> {
    if data.is_empty() || data.len() > MAX_PATH_COMMANDS {
        return Err(VectorError::InvalidPath);
    }

    let mut subpath_open = false;
    for command in data.iter().copied() {
        validate_command(command, &mut subpath_open)?;
    }

    if !matches!(data.first(), Some(PathCommandData::MoveTo(_))) {
        return Err(VectorError::InvalidPath);
    }
    Ok(())
}

fn validate_command(
    command: PathCommandData,
    subpath_open: &mut bool,
) -> Result<(), VectorError> {
    match command {
        PathCommandData::MoveTo(point) => {
            if !point.is_finite() {
                return Err(VectorError::InvalidPath);
            }
            *subpath_open = true;
        }
        PathCommandData::LineTo(point) => {
            if !*subpath_open || !point.is_finite() {
                return Err(VectorError::InvalidPath);
            }
        }
        PathCommandData::CubicTo {
            control1,
            control2,
            to,
        } => {
            if !*subpath_open
                || !control1.is_finite()
                || !control2.is_finite()
                || !to.is_finite()
            {
                return Err(VectorError::InvalidPath);
            }
        }
        PathCommandData::QuadraticTo { control, to } => {
            if !*subpath_open || !control.is_finite() || !to.is_finite() {
                return Err(VectorError::InvalidPath);
            }
        }
        PathCommandData::Close => {
            if !*subpath_open {
                return Err(VectorError::InvalidPath);
            }
            *subpath_open = false;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_builder_rejects_draw_commands_before_move_to_without_consuming_ids() {
        let commands = [PathCommandData::LineTo(Point::new(1.0, 1.0))];
        assert_eq!(VectorPath::build(&commands, 1).unwrap_err(), VectorError::InvalidPath);
    }

    #[test]
    fn path_builder_assigns_monotonic_node_ids() {
        let commands = [
            PathCommandData::MoveTo(Point::new(0.0, 0.0)),
            PathCommandData::LineTo(Point::new(4.0, 4.0)),
        ];
        let (path, next) = VectorPath::build(&commands, 1).unwrap();
        assert_eq!(path.commands()[0].id().get(), 1);
        assert_eq!(path.commands()[1].id().get(), 2);
        assert_eq!(next, 3);
    }
}
