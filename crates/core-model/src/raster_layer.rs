use crate::error::{Result, RpxError};

pub const MAX_LAYERS: usize = 256;
pub const MAX_LAYER_NAME_CHARS: usize = 128;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LayerId(pub u64);

#[derive(Debug, Clone)]
pub struct LayerMeta {
    pub id: LayerId,
    pub name: String,
    pub visible: bool,
    pub locked: bool,
    pub opacity: f32,
}

impl LayerMeta {
    pub fn new(id: LayerId, name: &str) -> Result<Self> {
        Ok(LayerMeta {
            id,
            name: Self::validated_name(name)?,
            visible: true,
            locked: false,
            opacity: 1.0,
        })
    }

    pub fn rename(&mut self, name: &str) -> Result<()> {
        self.name = Self::validated_name(name)?;
        Ok(())
    }

    fn validated_name(name: &str) -> Result<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(RpxError::InvalidArgument("layer name must not be empty".into()));
        }
        if trimmed.chars().count() > MAX_LAYER_NAME_CHARS {
            return Err(RpxError::InvalidArgument(format!(
                "layer name is longer than {MAX_LAYER_NAME_CHARS} characters"
            )));
        }
        if trimmed.chars().any(char::is_control) {
            return Err(RpxError::InvalidArgument(
                "layer name must not contain control characters".into(),
            ));
        }
        Ok(trimmed.to_owned())
    }
}
