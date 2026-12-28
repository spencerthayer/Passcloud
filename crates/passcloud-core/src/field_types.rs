//! The catalog of field types: every entry of the requirements' field library (2.1-2.13). A type's ID is its
//! name in kebab case.

use crate::schema::{Display, Interface, Sensitivity, Storage};

/// The shape a type's text must have, beyond what its storage asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Any,
    /// Only the explicit empty value.
    Null,
    BigInteger,
    Digits,
    Uuid,
    Json,
    Email,
    Otpauth,
    Url,
    Uri,
    Domain,
    Hostname,
    Ipv4,
    Ipv6,
    Cidr,
    Mac,
    Port,
    Year,
    /// A date no later than today.
    PastDate,
    /// `{start, end}` dates, in order.
    DateRange,
    /// `{start, end}` times. May pass midnight.
    TimeRange,
    Timezone,
    Currency,
    /// Luhn checksum.
    Card,
    Iban,
    Swift,
    Color,
}

/// What a field means, and how it is edited and shown unless a field says otherwise.
#[derive(Debug)]
pub struct FieldType {
    pub id: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub storage: Storage,
    pub interface: Interface,
    pub display: Display,
    pub sensitivity: Sensitivity,
    pub autofill: Option<&'static str>,
    pub format: Format,
}

#[allow(clippy::too_many_arguments)]
const fn t(
    id: &'static str,
    label: &'static str,
    group: &'static str,
    storage: Storage,
    interface: Interface,
    display: Display,
    sensitivity: Sensitivity,
    autofill: Option<&'static str>,
    format: Format,
) -> FieldType {
    FieldType { id, label, group, storage, interface, display, sensitivity, autofill, format }
}

static UNKNOWN: FieldType = t(
    "unknown",
    "Unknown",
    "Basic",
    Storage::Text,
    Interface::Input,
    Display::Concealed,
    Sensitivity::Secret,
    None,
    Format::Any,
);

use {Display as D, Format as F, Interface as I, Sensitivity as V, Storage as S};

#[rustfmt::skip]
static TYPES: &[FieldType] = &[
    // Basic
    t("short-text", "Short text", "Basic", S::Text, I::Input, D::Raw, V::General, None, F::Any),
    t("long-text", "Long text", "Basic", S::LongText, I::Textarea, D::Raw, V::General, None, F::Any),
    t("rich-text", "Rich text", "Basic", S::LongText, I::Markdown, D::Formatted, V::General, None, F::Any),
    t("markdown", "Markdown", "Basic", S::LongText, I::Markdown, D::Formatted, V::General, None, F::Any),
    t("code", "Code", "Basic", S::LongText, I::Code, D::CodeBlock, V::General, None, F::Any),
    t("integer", "Integer", "Basic", S::Integer, I::Number, D::Raw, V::General, None, F::Any),
    t("big-integer", "Big integer", "Basic", S::Text, I::Number, D::Raw, V::General, None, F::BigInteger),
    t("decimal", "Decimal", "Basic", S::Decimal, I::Number, D::Raw, V::General, None, F::Any),
    t("floating-point", "Floating point", "Basic", S::Decimal, I::Number, D::Raw, V::General, None, F::Any),
    t("boolean", "Boolean", "Basic", S::Boolean, I::Toggle, D::Boolean, V::General, None, F::Any),
    t("tri-state", "Tri-state", "Basic", S::TriState, I::Radio, D::Boolean, V::General, None, F::Any),
    t("uuid", "UUID", "Basic", S::Text, I::Input, D::Raw, V::General, None, F::Uuid),
    t("identifier", "Identifier", "Basic", S::Text, I::Input, D::Formatted, V::General, None, F::Any),
    t("json", "JSON", "Basic", S::Json, I::Json, D::JsonTree, V::General, None, F::Json),
    t("yaml", "YAML", "Basic", S::LongText, I::Code, D::CodeBlock, V::General, None, F::Any),
    t("xml", "XML", "Basic", S::LongText, I::Code, D::CodeBlock, V::General, None, F::Any),
    t("csv", "CSV", "Basic", S::LongText, I::Table, D::CodeBlock, V::General, None, F::Any),
    t("array", "Array", "Basic", S::List, I::Repeater, D::Raw, V::General, None, F::Any),
    t("object", "Object", "Basic", S::Object, I::Repeater, D::Formatted, V::General, None, F::Any),
    t("key-value-pairs", "Key-value pairs", "Basic", S::Object, I::KeyValue, D::Formatted, V::General, None, F::Any),
    t("binary", "Binary", "Basic", S::Binary, I::Textarea, D::Raw, V::General, None, F::Any),
    t("null", "Null", "Basic", S::Json, I::ReadOnly, D::Raw, V::General, None, F::Null),
    // Credentials
    t("username", "Username", "Credentials", S::Text, I::Input, D::Raw, V::General, Some("username"), F::Any),
    t("email-username", "Email username", "Credentials", S::Text, I::Input, D::Email, V::Private, Some("email"), F::Email),
    t("password", "Password", "Credentials", S::Text, I::Password, D::Concealed, V::Secret, Some("current-password"), F::Any),
    t("passphrase", "Passphrase", "Credentials", S::Text, I::Password, D::Concealed, V::Secret, Some("current-password"), F::Any),
    t("pin", "PIN", "Credentials", S::Text, I::Masked, D::Concealed, V::Secret, None, F::Digits),
    t("security-question", "Security question", "Credentials", S::Object, I::Masked, D::Concealed, V::Secret, Some("security-answer"), F::Any),
    t("recovery-code", "Recovery code", "Credentials", S::Text, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("recovery-code-set", "Recovery code set", "Credentials", S::List, I::Checklist, D::Concealed, V::Secret, None, F::Any),
    t("totp-secret", "TOTP secret", "Credentials", S::Text, I::Otp, D::Otp, V::Secret, Some("one-time-code"), F::Any),
    t("hotp-secret", "HOTP secret", "Credentials", S::Text, I::Otp, D::Otp, V::Secret, Some("one-time-code"), F::Any),
    t("otp-provisioning-uri", "OTP provisioning URI", "Credentials", S::Text, I::Otp, D::Otp, V::Secret, None, F::Otpauth),
    t("passkey", "Passkey", "Credentials", S::Object, I::Passkey, D::Passkey, V::Restricted, None, F::Any),
    t("hardware-security-key", "Hardware security key", "Credentials", S::Object, I::Passkey, D::Passkey, V::Private, None, F::Any),
    t("application-password", "Application password", "Credentials", S::Text, I::Password, D::Concealed, V::Secret, None, F::Any),
    t("api-key", "API key", "Credentials", S::Text, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("api-secret", "API secret", "Credentials", S::Text, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("bearer-token", "Bearer token", "Credentials", S::Text, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("oauth-client-id", "OAuth client ID", "Credentials", S::Text, I::Input, D::Raw, V::General, None, F::Any),
    t("oauth-client-secret", "OAuth client secret", "Credentials", S::Text, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("oauth-access-token", "OAuth access token", "Credentials", S::Text, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("oauth-refresh-token", "OAuth refresh token", "Credentials", S::Text, I::Masked, D::Concealed, V::Restricted, None, F::Any),
    t("jwt", "JWT", "Credentials", S::LongText, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("session-token", "Session token", "Credentials", S::Text, I::Masked, D::Concealed, V::Restricted, None, F::Any),
    t("http-authentication", "HTTP authentication", "Credentials", S::Object, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("cookie", "Cookie", "Credentials", S::LongText, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("license-key", "License key", "Credentials", S::Text, I::Input, D::Concealed, V::Confidential, None, F::Any),
    t("activation-code", "Activation code", "Credentials", S::Text, I::Input, D::Concealed, V::Confidential, None, F::Any),
    t("invitation-code", "Invitation code", "Credentials", S::Text, I::Input, D::Concealed, V::Confidential, None, F::Any),
    t("sso-provider", "SSO provider", "Credentials", S::Text, I::Autocomplete, D::Badge, V::General, None, F::Any),
    t("sign-in-method", "Sign-in method", "Credentials", S::Text, I::Dropdown, D::Badge, V::General, None, F::Any),
    t("digital-signature", "Digital signature", "Credentials", S::Object, I::ReadOnly, D::Fingerprint, V::Confidential, None, F::Any),
    // Cryptography
    t("ssh-private-key", "SSH private key", "Cryptography", S::LongText, I::KeyImport, D::Concealed, V::Restricted, None, F::Any),
    t("ssh-public-key", "SSH public key", "Cryptography", S::LongText, I::KeyImport, D::CodeBlock, V::General, None, F::Any),
    t("ssh-key-fingerprint", "SSH key fingerprint", "Cryptography", S::Text, I::Input, D::Fingerprint, V::General, None, F::Any),
    t("pem", "PEM", "Cryptography", S::LongText, I::KeyImport, D::Concealed, V::Secret, None, F::Any),
    t("pgp-private-key", "PGP private key", "Cryptography", S::LongText, I::KeyImport, D::Concealed, V::Restricted, None, F::Any),
    t("pgp-public-key", "PGP public key", "Cryptography", S::LongText, I::KeyImport, D::CodeBlock, V::General, None, F::Any),
    t("x509-certificate", "X.509 certificate", "Cryptography", S::LongText, I::KeyImport, D::Certificate, V::General, None, F::Any),
    t("certificate-chain", "Certificate chain", "Cryptography", S::List, I::KeyImport, D::Certificate, V::General, None, F::Any),
    t("certificate-signing-request", "Certificate signing request", "Cryptography", S::LongText, I::KeyImport, D::CodeBlock, V::General, None, F::Any),
    t("pkcs12-container", "PKCS#12 container", "Cryptography", S::Binary, I::KeyImport, D::Concealed, V::Restricted, None, F::Any),
    t("symmetric-encryption-key", "Symmetric encryption key", "Cryptography", S::Text, I::KeyImport, D::Concealed, V::Restricted, None, F::Any),
    t("asymmetric-key-pair", "Asymmetric key pair", "Cryptography", S::Object, I::KeyImport, D::Concealed, V::Restricted, None, F::Any),
    t("cryptographic-hash", "Cryptographic hash", "Cryptography", S::Text, I::Input, D::Fingerprint, V::General, None, F::Any),
    t("fingerprint", "Fingerprint", "Cryptography", S::Text, I::Input, D::Fingerprint, V::General, None, F::Any),
    t("cryptocurrency-private-key", "Cryptocurrency private key", "Cryptography", S::Text, I::KeyImport, D::Concealed, V::Restricted, None, F::Any),
    t("cryptocurrency-public-key", "Cryptocurrency public key", "Cryptography", S::Text, I::Input, D::Fingerprint, V::Private, None, F::Any),
    t("wallet-address", "Wallet address", "Cryptography", S::Text, I::Input, D::Formatted, V::Private, None, F::Any),
    t("mnemonic-recovery-phrase", "Mnemonic recovery phrase", "Cryptography", S::LongText, I::Masked, D::Concealed, V::Restricted, None, F::Any),
    t("extended-public-key", "Extended public key", "Cryptography", S::Text, I::Input, D::Fingerprint, V::Confidential, None, F::Any),
    t("extended-private-key", "Extended private key", "Cryptography", S::Text, I::KeyImport, D::Concealed, V::Restricted, None, F::Any),
    t("derivation-path", "Derivation path", "Cryptography", S::Text, I::Input, D::Raw, V::General, None, F::Any),
    // Network
    t("url", "URL", "Network", S::Text, I::Input, D::Link, V::General, None, F::Url),
    t("uri", "URI", "Network", S::Text, I::Input, D::Link, V::General, None, F::Uri),
    t("domain", "Domain", "Network", S::Text, I::Input, D::Link, V::General, None, F::Domain),
    t("hostname", "Hostname", "Network", S::Text, I::Input, D::Raw, V::General, None, F::Hostname),
    t("ipv4-address", "IPv4 address", "Network", S::Text, I::Input, D::Raw, V::General, None, F::Ipv4),
    t("ipv6-address", "IPv6 address", "Network", S::Text, I::Input, D::Raw, V::General, None, F::Ipv6),
    t("cidr-range", "CIDR range", "Network", S::Text, I::Input, D::Raw, V::General, None, F::Cidr),
    t("mac-address", "MAC address", "Network", S::Text, I::Input, D::Formatted, V::General, None, F::Mac),
    t("port", "Port", "Network", S::Integer, I::Number, D::Raw, V::General, None, F::Port),
    t("protocol", "Protocol", "Network", S::Text, I::Autocomplete, D::Badge, V::General, None, F::Any),
    t("network-endpoint", "Network endpoint", "Network", S::Object, I::Repeater, D::Formatted, V::General, None, F::Any),
    t("connection-string", "Connection string", "Network", S::Text, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("database-connection", "Database connection", "Network", S::Object, I::Repeater, D::Concealed, V::Secret, None, F::Any),
    t("ssh-connection", "SSH connection", "Network", S::Object, I::Repeater, D::Formatted, V::Confidential, None, F::Any),
    t("vpn-configuration", "VPN configuration", "Network", S::LongText, I::Code, D::Concealed, V::Secret, None, F::Any),
    t("proxy-configuration", "Proxy configuration", "Network", S::Object, I::Repeater, D::Formatted, V::Confidential, None, F::Any),
    t("dns-record", "DNS record", "Network", S::Object, I::Repeater, D::Formatted, V::General, None, F::Any),
    t("http-header", "HTTP header", "Network", S::Object, I::KeyValue, D::Concealed, V::Secret, None, F::Any),
    t("http-headers", "HTTP headers", "Network", S::List, I::KeyValue, D::Concealed, V::Secret, None, F::Any),
    t("environment-variable", "Environment variable", "Network", S::Object, I::KeyValue, D::Concealed, V::Secret, None, F::Any),
    t("environment-variable-set", "Environment variable set", "Network", S::Object, I::KeyValue, D::Concealed, V::Secret, None, F::Any),
    t("file-path", "File path", "Network", S::Text, I::Input, D::Raw, V::General, None, F::Any),
    t("network-share", "Network share", "Network", S::Text, I::Input, D::Raw, V::General, None, F::Any),
    t("container-image", "Container image", "Network", S::Text, I::Input, D::Raw, V::General, None, F::Any),
    t("git-repository", "Git repository", "Network", S::Text, I::Input, D::Link, V::General, None, F::Any),
    t("cloud-resource-identifier", "Cloud resource identifier", "Network", S::Text, I::Input, D::Raw, V::General, None, F::Any),
    t("wi-fi-ssid", "Wi-Fi SSID", "Network", S::Text, I::Input, D::Raw, V::General, None, F::Any),
    t("wi-fi-authentication", "Wi-Fi authentication", "Network", S::Text, I::Dropdown, D::Badge, V::General, None, F::Any),
    t("wi-fi-credential", "Wi-Fi credential", "Network", S::Text, I::Password, D::Concealed, V::Secret, None, F::Any),
    // Identity
    t("full-name", "Full name", "Identity", S::Text, I::Input, D::Raw, V::Private, None, F::Any),
    t("given-name", "Given name", "Identity", S::Text, I::Input, D::Raw, V::Private, Some("given-name"), F::Any),
    t("middle-name", "Middle name", "Identity", S::Text, I::Input, D::Raw, V::Private, None, F::Any),
    t("family-name", "Family name", "Identity", S::Text, I::Input, D::Raw, V::Private, Some("family-name"), F::Any),
    t("preferred-name", "Preferred name", "Identity", S::Text, I::Input, D::Raw, V::Private, None, F::Any),
    t("name-prefix", "Name prefix", "Identity", S::Text, I::Autocomplete, D::Raw, V::General, None, F::Any),
    t("name-suffix", "Name suffix", "Identity", S::Text, I::Autocomplete, D::Raw, V::General, None, F::Any),
    t("email-address", "Email address", "Identity", S::Text, I::Input, D::Email, V::Private, Some("email"), F::Email),
    t("telephone-number", "Telephone number", "Identity", S::Text, I::Input, D::Telephone, V::Private, Some("tel"), F::Any),
    t("address", "Address", "Identity", S::Object, I::Repeater, D::Formatted, V::Private, Some("street-address"), F::Any),
    t("street-address", "Street address", "Identity", S::LongText, I::Textarea, D::Raw, V::Private, Some("street-address"), F::Any),
    t("city", "City", "Identity", S::Text, I::Input, D::Raw, V::Private, Some("address-level2"), F::Any),
    t("state-or-province", "State or province", "Identity", S::Text, I::Autocomplete, D::Raw, V::Private, Some("address-level1"), F::Any),
    t("postal-code", "Postal code", "Identity", S::Text, I::Input, D::Raw, V::Private, Some("postal-code"), F::Any),
    t("country", "Country", "Identity", S::Text, I::Autocomplete, D::Raw, V::General, Some("country"), F::Any),
    t("nationality", "Nationality", "Identity", S::Text, I::Autocomplete, D::Raw, V::Private, None, F::Any),
    t("language", "Language", "Identity", S::Text, I::Autocomplete, D::Raw, V::General, None, F::Any),
    t("birth-date", "Birth date", "Identity", S::Date, I::Calendar, D::Formatted, V::Private, Some("bday"), F::PastDate),
    t("government-identifier", "Government identifier", "Identity", S::Text, I::Masked, D::Concealed, V::Confidential, None, F::Any),
    t("social-security-number", "Social Security number", "Identity", S::Text, I::Masked, D::Concealed, V::Secret, None, F::Any),
    t("tax-identifier", "Tax identifier", "Identity", S::Text, I::Masked, D::Concealed, V::Confidential, None, F::Any),
    t("passport-number", "Passport number", "Identity", S::Text, I::Masked, D::Concealed, V::Confidential, None, F::Any),
    t("driver-license-number", "Driver license number", "Identity", S::Text, I::Masked, D::Concealed, V::Confidential, None, F::Any),
    t("membership-number", "Membership number", "Identity", S::Text, I::Input, D::Raw, V::Private, None, F::Any),
    t("employee-number", "Employee number", "Identity", S::Text, I::Input, D::Raw, V::Private, None, F::Any),
    t("signature", "Signature", "Identity", S::Object, I::Drawing, D::Thumbnail, V::Confidential, None, F::Any),
    t("photograph", "Photograph", "Identity", S::Object, I::Camera, D::Thumbnail, V::Private, None, F::Any),
    t("emergency-contact", "Emergency contact", "Identity", S::Reference, I::RecordPicker, D::Related, V::Private, None, F::Any),
    // Financial
    t("currency-amount", "Currency amount", "Financial", S::Decimal, I::Number, D::Currency, V::General, None, F::Any),
    t("currency", "Currency", "Financial", S::Text, I::Dropdown, D::Raw, V::General, None, F::Currency),
    t("credit-card-number", "Credit card number", "Financial", S::Text, I::Masked, D::Concealed, V::Confidential, Some("cc-number"), F::Card),
    t("debit-card-number", "Debit card number", "Financial", S::Text, I::Masked, D::Concealed, V::Confidential, Some("cc-number"), F::Card),
    t("cardholder-name", "Cardholder name", "Financial", S::Text, I::Input, D::Raw, V::Private, Some("cc-name"), F::Any),
    t("card-verification-code", "Card verification code", "Financial", S::Text, I::Masked, D::Concealed, V::Restricted, Some("cc-csc"), F::Digits),
    t("card-expiration", "Card expiration", "Financial", S::Month, I::Calendar, D::Expiry, V::Private, Some("cc-exp"), F::Any),
    t("card-issuer", "Card issuer", "Financial", S::Text, I::Autocomplete, D::Raw, V::General, None, F::Any),
    t("bank-account-number", "Bank account number", "Financial", S::Text, I::Masked, D::Concealed, V::Confidential, None, F::Any),
    t("routing-number", "Routing number", "Financial", S::Text, I::Input, D::Raw, V::Private, None, F::Any),
    t("iban", "IBAN", "Financial", S::Text, I::Input, D::Concealed, V::Confidential, None, F::Iban),
    t("swift-bic", "SWIFT/BIC", "Financial", S::Text, I::Input, D::Raw, V::General, None, F::Swift),
    t("sort-code", "Sort code", "Financial", S::Text, I::Input, D::Formatted, V::Private, None, F::Any),
    t("cryptocurrency-amount", "Cryptocurrency amount", "Financial", S::Decimal, I::Number, D::Raw, V::Private, None, F::Any),
    t("percentage", "Percentage", "Financial", S::Decimal, I::Number, D::Percentage, V::General, None, F::Any),
    t("interest-rate", "Interest rate", "Financial", S::Decimal, I::Number, D::Percentage, V::General, None, F::Any),
    t("recurring-cost", "Recurring cost", "Financial", S::Object, I::Repeater, D::Currency, V::General, None, F::Any),
    t("financial-institution", "Financial institution", "Financial", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    // Time
    t("date", "Date", "Time", S::Date, I::Calendar, D::Formatted, V::General, None, F::Any),
    t("time", "Time", "Time", S::Time, I::TimePicker, D::Formatted, V::General, None, F::Any),
    t("date-and-time", "Date and time", "Time", S::DateTime, I::Calendar, D::Formatted, V::General, None, F::Any),
    t("timestamp", "Timestamp", "Time", S::DateTime, I::Calendar, D::RelativeDate, V::General, None, F::Any),
    t("month-and-year", "Month and year", "Time", S::Month, I::Calendar, D::Formatted, V::General, None, F::Any),
    t("year", "Year", "Time", S::Integer, I::Number, D::Raw, V::General, None, F::Year),
    t("date-range", "Date range", "Time", S::Object, I::RangePicker, D::Formatted, V::General, None, F::DateRange),
    t("time-range", "Time range", "Time", S::Object, I::RangePicker, D::Formatted, V::General, None, F::TimeRange),
    t("duration", "Duration", "Time", S::Duration, I::Number, D::Formatted, V::General, None, F::Any),
    t("timezone", "Timezone", "Time", S::Text, I::Autocomplete, D::Raw, V::General, None, F::Timezone),
    t("recurrence", "Recurrence", "Time", S::Text, I::Recurrence, D::Formatted, V::General, None, F::Any),
    t("expiration-date", "Expiration date", "Time", S::Date, I::Calendar, D::Expiry, V::General, None, F::Any),
    t("renewal-date", "Renewal date", "Time", S::Date, I::Calendar, D::Countdown, V::General, None, F::Any),
    t("rotation-interval", "Rotation interval", "Time", S::Duration, I::Number, D::Formatted, V::General, None, F::Any),
    t("reminder", "Reminder", "Time", S::DateTime, I::Calendar, D::RelativeDate, V::General, None, F::Any),
    t("countdown", "Countdown", "Time", S::Computed, I::ReadOnly, D::Countdown, V::General, None, F::Any),
    // Selection
    t("single-choice", "Single choice", "Selection", S::Text, I::Dropdown, D::Badge, V::General, None, F::Any),
    t("multiple-choice", "Multiple choice", "Selection", S::List, I::MultiSelect, D::Tags, V::General, None, F::Any),
    t("radio-selection", "Radio selection", "Selection", S::Text, I::Radio, D::Badge, V::General, None, F::Any),
    t("checkbox-selection", "Checkbox selection", "Selection", S::List, I::Checkboxes, D::Tags, V::General, None, F::Any),
    t("hierarchical-selection", "Hierarchical selection", "Selection", S::Text, I::Tree, D::Formatted, V::General, None, F::Any),
    t("single-choice-cards", "Single choice cards", "Selection", S::Text, I::Cards, D::Badge, V::General, None, F::Any),
    t("multiple-choice-cards", "Multiple choice cards", "Selection", S::List, I::Cards, D::Tags, V::General, None, F::Any),
    t("tags", "Tags", "Selection", S::List, I::Tags, D::Tags, V::General, None, F::Any),
    t("status", "Status", "Selection", S::Text, I::Dropdown, D::Badge, V::General, None, F::Any),
    t("priority", "Priority", "Selection", S::Text, I::Dropdown, D::Badge, V::General, None, F::Any),
    t("category", "Category", "Selection", S::Text, I::Autocomplete, D::Badge, V::General, None, F::Any),
    t("slider", "Slider", "Selection", S::Decimal, I::Slider, D::Gauge, V::General, None, F::Any),
    t("range", "Range", "Selection", S::Object, I::DualSlider, D::Formatted, V::General, None, F::Any),
    t("rating", "Rating", "Selection", S::Integer, I::Slider, D::Rating, V::General, None, F::Any),
    t("score", "Score", "Selection", S::Decimal, I::Number, D::Gauge, V::General, None, F::Any),
    t("progress", "Progress", "Selection", S::Decimal, I::Slider, D::Progress, V::General, None, F::Any),
    t("severity", "Severity", "Selection", S::Text, I::Dropdown, D::Badge, V::General, None, F::Any),
    t("risk-level", "Risk level", "Selection", S::Text, I::Dropdown, D::Badge, V::General, None, F::Any),
    t("measurement", "Measurement", "Selection", S::Decimal, I::Number, D::Formatted, V::General, None, F::Any),
    t("weight", "Weight", "Selection", S::Decimal, I::Number, D::Formatted, V::General, None, F::Any),
    t("length", "Length", "Selection", S::Decimal, I::Number, D::Formatted, V::General, None, F::Any),
    t("temperature", "Temperature", "Selection", S::Decimal, I::Number, D::Formatted, V::General, None, F::Any),
    t("storage-capacity", "Storage capacity", "Selection", S::Decimal, I::Number, D::Formatted, V::General, None, F::Any),
    t("bandwidth", "Bandwidth", "Selection", S::Decimal, I::Number, D::Formatted, V::General, None, F::Any),
    t("color", "Color", "Selection", S::Text, I::Color, D::Swatch, V::General, None, F::Color),
    t("icon", "Icon", "Selection", S::Text, I::Icon, D::Raw, V::General, None, F::Any),
    t("emoji", "Emoji", "Selection", S::Text, I::Emoji, D::Raw, V::General, None, F::Any),
    // Geographic
    t("coordinates", "Coordinates", "Geographic", S::Object, I::Map, D::Map, V::Private, None, F::Any),
    t("location", "Location", "Geographic", S::Object, I::Map, D::Map, V::Private, None, F::Any),
    t("geographic-point", "Geographic point", "Geographic", S::Object, I::Map, D::Map, V::Private, None, F::Any),
    t("geographic-path", "Geographic path", "Geographic", S::List, I::Map, D::Map, V::Private, None, F::Any),
    t("geographic-polygon", "Geographic polygon", "Geographic", S::List, I::Map, D::Map, V::Private, None, F::Any),
    t("geographic-collection", "Geographic collection", "Geographic", S::List, I::Map, D::Map, V::Private, None, F::Any),
    t("geohash", "Geohash", "Geographic", S::Text, I::Input, D::Raw, V::Private, None, F::Any),
    t("plus-code", "Plus Code", "Geographic", S::Text, I::Input, D::Raw, V::Private, None, F::Any),
    t("elevation", "Elevation", "Geographic", S::Decimal, I::Number, D::Formatted, V::General, None, F::Any),
    // Files
    t("file", "File", "Files", S::Object, I::Upload, D::Raw, V::General, None, F::Any),
    t("multiple-files", "Multiple files", "Files", S::List, I::Upload, D::Gallery, V::General, None, F::Any),
    t("image", "Image", "Files", S::Object, I::Upload, D::Thumbnail, V::General, None, F::Any),
    t("image-gallery", "Image gallery", "Files", S::List, I::Upload, D::Gallery, V::General, None, F::Any),
    t("pdf", "PDF", "Files", S::Object, I::Upload, D::Thumbnail, V::General, None, F::Any),
    t("document", "Document", "Files", S::Object, I::Upload, D::Raw, V::General, None, F::Any),
    t("audio", "Audio", "Files", S::Object, I::Upload, D::Raw, V::General, None, F::Any),
    t("video", "Video", "Files", S::Object, I::Upload, D::Thumbnail, V::General, None, F::Any),
    t("voice-note", "Voice note", "Files", S::Object, I::Upload, D::Raw, V::General, None, F::Any),
    t("drawing", "Drawing", "Files", S::Object, I::Drawing, D::Thumbnail, V::General, None, F::Any),
    t("screenshot", "Screenshot", "Files", S::Object, I::Camera, D::Thumbnail, V::General, None, F::Any),
    t("document-scan", "Document scan", "Files", S::Object, I::Camera, D::Thumbnail, V::Private, None, F::Any),
    t("ocr-text", "OCR text", "Files", S::LongText, I::Textarea, D::Raw, V::Private, None, F::Any),
    t("barcode", "Barcode", "Files", S::Text, I::Camera, D::Barcode, V::General, None, F::Any),
    t("qr-code", "QR code", "Files", S::Text, I::Camera, D::QrCode, V::Confidential, None, F::Any),
    t("digital-certificate-file", "Digital certificate file", "Files", S::Object, I::Upload, D::Certificate, V::General, None, F::Any),
    t("configuration-file", "Configuration file", "Files", S::Object, I::Upload, D::CodeBlock, V::Confidential, None, F::Any),
    t("archive", "Archive", "Files", S::Object, I::Upload, D::Raw, V::General, None, F::Any),
    t("binary-object", "Binary object", "Files", S::Object, I::Upload, D::Raw, V::General, None, F::Any),
    // Relationships
    t("record-reference", "Record reference", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("one-to-one", "One-to-one", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("many-to-one", "Many-to-one", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("one-to-many", "One-to-many", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("many-to-many", "Many-to-many", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("polymorphic-reference", "Polymorphic reference", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("self-reference", "Self-reference", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("parent-child", "Parent-child", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("credential-reference", "Credential reference", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("attachment-reference", "Attachment reference", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("reverse-relationship", "Reverse relationship", "Relationships", S::Computed, I::ReadOnly, D::RelatedCount, V::General, None, F::Any),
    t("field-reference", "Field reference", "Relationships", S::Reference, I::RecordPicker, D::Related, V::General, None, F::Any),
    t("lookup", "Lookup", "Relationships", S::Computed, I::ReadOnly, D::Related, V::General, None, F::Any),
    t("rollup", "Rollup", "Relationships", S::Computed, I::ReadOnly, D::Formatted, V::General, None, F::Any),
    // Composite
    t("field-group", "Field group", "Composite", S::Object, I::Repeater, D::Formatted, V::General, None, F::Any),
    t("repeater", "Repeater", "Composite", S::List, I::Repeater, D::Formatted, V::General, None, F::Any),
    t("repeating-section", "Repeating section", "Composite", S::List, I::Repeater, D::Formatted, V::General, None, F::Any),
    t("dynamic-object", "Dynamic object", "Composite", S::Object, I::KeyValue, D::Formatted, V::General, None, F::Any),
    t("dictionary", "Dictionary", "Composite", S::Object, I::KeyValue, D::Formatted, V::General, None, F::Any),
    t("content-builder", "Content builder", "Composite", S::List, I::Repeater, D::Formatted, V::General, None, F::Any),
    t("table", "Table", "Composite", S::List, I::Table, D::Formatted, V::General, None, F::Any),
    t("checklist", "Checklist", "Composite", S::List, I::Checklist, D::Formatted, V::General, None, F::Any),
    t("ordered-list", "Ordered list", "Composite", S::List, I::Repeater, D::Formatted, V::General, None, F::Any),
    t("unordered-list", "Unordered list", "Composite", S::List, I::Repeater, D::Formatted, V::General, None, F::Any),
    t("tree", "Tree", "Composite", S::Json, I::Tree, D::JsonTree, V::General, None, F::Any),
    t("matrix", "Matrix", "Composite", S::Json, I::Table, D::Formatted, V::General, None, F::Any),
    t("variant", "Variant", "Composite", S::Object, I::Repeater, D::Formatted, V::General, None, F::Any),
    // Calculated
    t("formula", "Formula", "Calculated", S::Computed, I::ReadOnly, D::Formatted, V::General, None, F::Any),
    t("concatenation", "Concatenation", "Calculated", S::Computed, I::ReadOnly, D::Formatted, V::General, None, F::Any),
    t("conditional-value", "Conditional value", "Calculated", S::Computed, I::ReadOnly, D::Formatted, V::General, None, F::Any),
    t("count", "Count", "Calculated", S::Computed, I::ReadOnly, D::Raw, V::General, None, F::Any),
    t("sum", "Sum", "Calculated", S::Computed, I::ReadOnly, D::Formatted, V::General, None, F::Any),
    t("average", "Average", "Calculated", S::Computed, I::ReadOnly, D::Formatted, V::General, None, F::Any),
    t("minimum", "Minimum", "Calculated", S::Computed, I::ReadOnly, D::Formatted, V::General, None, F::Any),
    t("maximum", "Maximum", "Calculated", S::Computed, I::ReadOnly, D::Formatted, V::General, None, F::Any),
    t("age", "Age", "Calculated", S::Computed, I::ReadOnly, D::RelativeDate, V::General, None, F::Any),
    t("days-until-expiry", "Days until expiry", "Calculated", S::Computed, I::ReadOnly, D::Countdown, V::General, None, F::Any),
    t("password-strength", "Password strength", "Calculated", S::Computed, I::ReadOnly, D::Strength, V::General, None, F::Any),
    t("password-reuse", "Password reuse", "Calculated", S::Computed, I::ReadOnly, D::Badge, V::General, None, F::Any),
    t("breach-status", "Breach status", "Calculated", S::Computed, I::ReadOnly, D::Badge, V::General, None, F::Any),
    t("credential-age", "Credential age", "Calculated", S::Computed, I::ReadOnly, D::RelativeDate, V::General, None, F::Any),
    t("security-score", "Security score", "Calculated", S::Computed, I::ReadOnly, D::Gauge, V::General, None, F::Any),
    t("completion-percentage", "Completion percentage", "Calculated", S::Computed, I::ReadOnly, D::Percentage, V::General, None, F::Any),
    t("generated-identifier", "Generated identifier", "Calculated", S::Computed, I::ReadOnly, D::Raw, V::General, None, F::Any),
    t("generated-url", "Generated URL", "Calculated", S::Computed, I::ReadOnly, D::Link, V::General, None, F::Any),
    t("generated-qr-code", "Generated QR code", "Calculated", S::Computed, I::ReadOnly, D::QrCode, V::Secret, None, F::Any),
    t("record-title", "Record title", "Calculated", S::Computed, I::ReadOnly, D::Raw, V::General, None, F::Any),
];

/// Every built-in type, grouped in the order of the requirements.
pub fn field_types() -> &'static [FieldType] {
    TYPES
}

/// A type this version does not know is handled as concealed, secret text.
pub fn field_type(id: &str) -> &'static FieldType {
    TYPES.iter().find(|t| t.id == id).unwrap_or(&UNKNOWN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_kebab_case() {
        let mut seen = std::collections::HashSet::new();
        for kind in field_types() {
            assert!(seen.insert(kind.id), "{}", kind.id);
            assert!(kind.id.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-')), "{}", kind.id);
        }
    }

    #[test]
    fn unknown_types_fail_closed() {
        for id in ["", "from-a-newer-version", "Password"] {
            let kind = field_type(id);
            assert_eq!(kind.id, "unknown");
            assert!(kind.sensitivity.is_secret() && kind.display == Display::Concealed);
        }
    }

    #[test]
    fn secrets_are_classified() {
        for id in ["password", "pin", "api-key", "totp-secret", "recovery-code-set", "card-verification-code"] {
            assert!(field_type(id).sensitivity.is_secret(), "{id}");
        }
        for id in ["mnemonic-recovery-phrase", "cryptocurrency-private-key", "extended-private-key"] {
            assert_eq!(field_type(id).sensitivity, Sensitivity::Restricted, "{id}");
        }
        for id in ["credit-card-number", "passport-number", "tax-identifier"] {
            assert!(field_type(id).sensitivity >= Sensitivity::Confidential, "{id}");
        }
    }
}
