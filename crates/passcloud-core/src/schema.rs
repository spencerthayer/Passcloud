//! What a record can hold: field types, field definitions and schemas. Built-in templates and the user's own
//! collections are both a [`Schema`].
//!
//! Four things stay independent: how a value is stored ([`Storage`]), what it means (the field type), how it
//! is edited ([`Interface`]) and how it is shown ([`Display`]). None of the last two can weaken
//! [`Sensitivity`].

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::field_types::{FieldType, field_type};

/// How a value is held in a record. Identifiers such as PINs and account numbers are `Text`, so that
/// leading zeros and spacing survive.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Storage {
    Text,
    LongText,
    Integer,
    Decimal,
    Boolean,
    /// Yes, no or unknown.
    TriState,
    /// `2027-03-01`.
    Date,
    /// `13:45` or `13:45:00`.
    Time,
    /// `2027-03-01T13:45:00Z`, with an offset or `Z`.
    DateTime,
    /// A month: `2027-03`.
    Month,
    /// Whole seconds.
    Duration,
    Json,
    /// Several values of one kind.
    List,
    /// Named values, described by [`FieldDef::fields`].
    Object,
    /// Base64.
    Binary,
    /// Links to other records.
    Reference,
    /// Worked out from other fields. Never stored.
    Computed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Interface {
    Input,
    Textarea,
    Autocomplete,
    Masked,
    Markdown,
    Code,
    Number,
    Slider,
    DualSlider,
    Toggle,
    Dropdown,
    Radio,
    Checkboxes,
    Cards,
    MultiSelect,
    Tree,
    Tags,
    Password,
    Otp,
    Passkey,
    KeyImport,
    Calendar,
    TimePicker,
    RangePicker,
    Recurrence,
    Upload,
    Camera,
    Drawing,
    Color,
    Icon,
    Emoji,
    Map,
    Json,
    KeyValue,
    Repeater,
    Table,
    Checklist,
    RecordPicker,
    ReadOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Display {
    Raw,
    Formatted,
    Concealed,
    Strength,
    LargeType,
    Otp,
    Passkey,
    Link,
    Email,
    Telephone,
    Badge,
    Tags,
    Boolean,
    Rating,
    Progress,
    Gauge,
    Percentage,
    Currency,
    RelativeDate,
    Countdown,
    Expiry,
    Swatch,
    Avatar,
    Thumbnail,
    Gallery,
    QrCode,
    Barcode,
    Map,
    Related,
    RelatedCount,
    JsonTree,
    CodeBlock,
    Certificate,
    Fingerprint,
    Diff,
    Sparkline,
    Chart,
}

/// How the unlocked record detail starts. Does not change the field's sensitivity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FieldVisibility {
    Hidden,
    AlwaysShow,
    #[default]
    #[serde(other)]
    Default,
}

impl FieldVisibility {
    fn is_default(&self) -> bool {
        *self == Self::Default
    }
}

/// How a value is handled after decryption. Everything is encrypted at rest, `General` too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Sensitivity {
    #[default]
    General,
    Private,
    /// Shown partly masked.
    Confidential,
    /// Concealed, never searched.
    Secret,
    /// Also needs the master password again before it is shown.
    Restricted,
    /// Used on the user's behalf, never shown or copied.
    OperationOnly,
}

impl Sensitivity {
    /// Whether the value is hidden until asked for, and left out of search and usage history.
    pub fn is_secret(self) -> bool {
        self >= Self::Secret
    }
}

/// A check on a value. Empty values pass every check except being required.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "rule", rename_all = "camelCase")]
pub enum Rule {
    MinLength {
        value: u32,
    },
    MaxLength {
        value: u32,
    },
    Min {
        value: f64,
    },
    Max {
        value: f64,
    },
    /// Digits after the point.
    Precision {
        digits: u8,
    },
    Pattern {
        pattern: String,
    },
    OneOf {
        values: Vec<String>,
    },
    NoneOf {
        values: Vec<String>,
    },
    /// Compared with another date or number field: `after`, `before`, `equals`.
    After {
        field: String,
    },
    Before {
        field: String,
    },
    Equals {
        field: String,
    },
    /// Bytes, for files.
    MaxSize {
        bytes: u64,
    },
    /// Media types, for files: `image/*`, `application/pdf`.
    Accept {
        types: Vec<String>,
    },
}

/// A rule with the words to show when it fails.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    #[serde(flatten)]
    pub rule: Rule,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
}

impl From<Rule> for Check {
    fn from(rule: Rule) -> Self {
        Self { rule, message: String::new() }
    }
}

/// When a field is shown or required. There is no code here, only comparisons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Condition {
    Equals { field: String, value: Value },
    NotEquals { field: String, value: Value },
    In { field: String, values: Vec<Value> },
    Filled { field: String },
    Blank { field: String },
    Greater { field: String, value: f64 },
    Less { field: String, value: f64 },
    All { of: Vec<Condition> },
    Any { of: Vec<Condition> },
}

/// What a reference field may point at.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relation {
    /// Schema IDs. Any record when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub schemas: Vec<String>,
    #[serde(default)]
    pub many: bool,
}

/// Settings of the editor and display.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Options {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    /// `kg`, `GB`, or an ISO currency code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

impl Options {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

fn no(flag: &bool) -> bool {
    !*flag
}

/// One field of a schema, or a field added to a single record. Its `id` never changes, so renaming or moving
/// it keeps values and links.
///
/// A `None` means "as the field type says"; read through the methods.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldDef {
    pub id: String,
    pub label: String,
    /// A [`FieldType`] ID. One this version does not know is read as concealed text.
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage: Option<Storage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<Interface>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display: Option<Display>,
    #[serde(default, skip_serializing_if = "FieldVisibility::is_default")]
    pub visibility: FieldVisibility,
    #[serde(default, skip_serializing_if = "Options::is_default")]
    pub options: Options,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub help: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub placeholder: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "no")]
    pub required: bool,
    /// No other record of the schema may hold the same value.
    #[serde(default, skip_serializing_if = "no")]
    pub unique: bool,
    /// Holds several values, as a list.
    #[serde(default, skip_serializing_if = "no")]
    pub repeated: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "no")]
    pub hidden: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub searchable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copyable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exportable: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitivity: Option<Sensitivity>,
    /// `username`, `current-password`, `cc-number` and the other autofill roles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub autofill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clipboard_seconds: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<Check>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible_when: Option<Condition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_when: Option<Condition>,
    /// The [`Section`] it belongs to.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub section: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relation: Option<Relation>,
    /// For computed fields, in the language of `formula`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    /// The parts of an [`Storage::Object`], or of each entry of a repeater.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldDef>,
    #[serde(default, skip_serializing_if = "no")]
    pub deprecated: bool,
    /// What a newer version wrote.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl FieldDef {
    pub fn new(id: impl Into<String>, label: impl Into<String>, kind: impl Into<String>) -> Self {
        Self { id: id.into(), label: label.into(), kind: kind.into(), ..Self::default() }
    }

    pub fn field_type(&self) -> &'static FieldType {
        field_type(&self.kind)
    }

    pub fn storage(&self) -> Storage {
        self.storage.unwrap_or(self.field_type().storage)
    }

    pub fn interface(&self) -> Interface {
        self.interface.unwrap_or(self.field_type().interface)
    }

    pub fn display(&self) -> Display {
        self.display.unwrap_or(self.field_type().display)
    }

    /// A definition can raise what its type says, never lower it: an imported template cannot make a
    /// password searchable.
    pub fn sensitivity(&self) -> Sensitivity {
        self.sensitivity.unwrap_or_default().max(self.field_type().sensitivity)
    }

    /// The most guarded of the field and the parts inside it. Opening the field shows them all, so this is
    /// what asking for the master password again goes by.
    pub fn highest(&self) -> Sensitivity {
        self.fields.iter().map(FieldDef::highest).fold(self.sensitivity(), Sensitivity::max)
    }

    pub fn is_secret(&self) -> bool {
        self.sensitivity().is_secret() || self.fields.iter().any(FieldDef::is_secret)
    }

    pub fn searchable(&self) -> bool {
        !self.is_secret() && self.searchable.unwrap_or(true)
    }

    pub fn copyable(&self) -> bool {
        self.sensitivity() < Sensitivity::OperationOnly && self.copyable.unwrap_or(true)
    }

    pub fn autofill(&self) -> Option<&str> {
        self.autofill.as_deref().or(self.field_type().autofill)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub id: String,
    pub label: String,
}

/// A template or a collection the user made. It holds no records' data, so it can be shared.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schema {
    pub id: String,
    pub version: u32,
    pub name: String,
    /// The heading it is listed under.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub group: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub icon: String,
    /// How a record is titled when the user gives none: `{hostname} ({environment})`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sections: Vec<Section>,
    pub fields: Vec<FieldDef>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Schema {
    pub fn field(&self, id: &str) -> Option<&FieldDef> {
        self.fields.iter().find(|f| f.id == id)
    }
}
