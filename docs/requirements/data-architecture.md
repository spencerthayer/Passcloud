<!-- Sections 1-19, pasted 2026-12-07. Verbatim. Not built unless docs/v4-spec.md says so. -->

Personal password manager and extensible encrypted data vault

The architecture should combine four concepts:

* 1Password: Purpose-built record templates, credential management, passkeys, autofill and security monitoring.

* LastPass: Form filling, secure notes, credential management and structured personal information.

* Codebook: Arbitrary fields, reusable custom labels, configurable field behavior and flexible record structures.

* Directus: Metadata-driven schemas, independent storage types, editing interfaces, display components, relationships, validation and conditional logic.

The resulting application would be a schema-driven encrypted relational data vault, rather than a conventional password manager with a fixed set of record categories.

Codebook already implements a limited version of this concept through its customizable labels and field modes. 1Password supports custom fields and sections, but provides a more predefined set of record categories. The proposed architecture would extend both approaches into a general-purpose data modeling system. 1Password Support +3

1. Architectural hierarchy

Entity	Responsibility
Account	User identity and authentication
Vault	Independent encryption and sharing boundary
Collection	User-defined logical database table
Schema	Definition of a collection’s structure
Template	Reusable starting configuration for records
Record	Individual stored item
Section	Logical group of fields
Field definition	Reusable type, validation and behavior configuration
Field instance	Actual field belonging to a record
Field value	Encrypted stored data
Relationship	Association between records
Attachment	Encrypted file or binary object
Revision	Historical version of a record
View	Saved presentation, filtering and sorting configuration
Action	Controlled operation associated with a record or field

Collections should not necessarily correspond to physical SQL tables. A fixed physical schema with dynamic logical schemas would make encryption, synchronization, migration and custom record definitions substantially easier to manage.

2. Complete field type catalog

The following is the proposed built-in field library. Every field should support configurable labels, validation, display behavior and security settings where applicable.

2.1 Basic data fields

Field	Logical storage	Editing interface
Short text	String	Single-line input
Long text	Text	Multiline input
Rich text	Structured document	Rich-text editor
Markdown	Text	Markdown editor
Code	Text	Syntax-highlighted editor
Integer	Integer	Numeric input
Big integer	Big integer	Numeric input
Decimal	Decimal	Precision-aware input
Floating point	Float	Numeric input
Boolean	Boolean	Toggle or checkbox
Tri-state	Nullable Boolean	Yes, no, unknown
UUID	UUID	Input or generator
Identifier	String	Formatted identifier input
JSON	JSON	Structured tree editor
YAML	Text	YAML editor
XML	Text	XML editor
CSV	Text or array	Delimited data editor
Array	Array	Editable list
Object	Object	Nested fields
Key-value pairs	Object or list	Key-value editor
Binary	Bytes	Binary or hexadecimal editor
Null	Null	Explicit empty value

Identifiers such as account numbers, telephone numbers and PINs must be stored as strings rather than integers. Leading zeros and formatting can be significant.

2.2 Credentials and authentication

These should be first-class semantic field types, rather than variations of an ordinary password input.

Field	Special behavior
Username	Login autofill
Email username	Email validation and autofill
Password	Masking, generation, history, strength analysis
Passphrase	Word-based generation
PIN	Configurable length and numeric generation
Security question	Question and secret answer
Recovery code	Single-use recovery tracking
Recovery code set	Multiple codes with individual usage states
TOTP secret	Time-based OTP generation
HOTP secret	Counter-based OTP generation
OTP provisioning URI	Import from otpauth://
Passkey	WebAuthn credential management
Hardware security key	Registration and device metadata
Application password	Separate application-specific credential
API key	Masking, service identification and rotation metadata
API secret	Concealed secret value
Bearer token	Authorization header integration
OAuth client ID	Application identifier
OAuth client secret	Concealed OAuth credential
OAuth access token	Expiration-aware token storage
OAuth refresh token	Restricted long-lived token storage
JWT	Local token decoding and expiry inspection
Session token	Restricted temporary credential storage
HTTP authentication	Authentication configuration
Cookie	Secure cookie storage and metadata
License key	Formatted key input
Activation code	Formatted activation value
Invitation code	Optional expiration and usage tracking
SSO provider	Identity provider selection
Sign-in method	Password, passkey, OAuth, SAML, hardware key, etc.
Digital signature	Signature data and verification metadata

Passkeys, OTP secrets and cryptographic keys require dedicated implementations. Their underlying representation may contain strings or binary data, but their use must be mediated by protocol-aware components.

2.3 Cryptographic fields

Field	Special behavior
SSH private key	Import, generate and authorized signing
SSH public key	Copy, fingerprint and export
SSH key fingerprint	Algorithm-aware formatting
PEM	Parse and validate PEM blocks
PGP private key	Encrypted key storage
PGP public key	Public key export
X.509 certificate	Subject, issuer and expiration inspection
Certificate chain	Ordered certificate collection
Certificate signing request	CSR inspection and export
PKCS#12 container	Encrypted binary credential bundle
Symmetric encryption key	Secure key generation
Asymmetric key pair	Public/private key association
Cryptographic hash	Algorithm-aware validation
Fingerprint	Hexadecimal or Base64 representation
Cryptocurrency private key	Chain-specific key storage
Cryptocurrency public key	Public key representation
Wallet address	Network-specific validation
Mnemonic recovery phrase	BIP-39 and other supported mnemonic formats
Extended public key	Wallet derivation metadata
Extended private key	Restricted private key handling
Derivation path	HD wallet path validation

Private keys should support operations such as signing without requiring the raw secret to be copied out of the vault.

2.4 Network and infrastructure

Field	Special behavior
URL	Open, validate and associate with autofill
URI	Configurable protocol handling
Domain	Domain normalization
Hostname	Host identification
IPv4 address	Address validation
IPv6 address	Address validation
CIDR range	Subnet validation
MAC address	Hardware address formatting
Port	Range validation
Protocol	Protocol selection
Network endpoint	Host, port and protocol
Connection string	Structured connection configuration
Database connection	Driver-specific connection details
SSH connection	SSH connection configuration
VPN configuration	Profile storage and export
Proxy configuration	Host, port and authentication
DNS record	Record name, type, value and TTL
HTTP header	Name-value pair
HTTP headers	Repeatable header collection
Environment variable	Variable name and value
Environment variable set	Structured environment configuration
File path	Operating system path
Network share	SMB, NFS or other resource location
Container image	Registry, image and tag
Git repository	Repository URL and reference
Cloud resource identifier	ARN, resource ID or equivalent
Wi-Fi SSID	Network identifier
Wi-Fi authentication	Security protocol selection
Wi-Fi credential	Network password and QR generation

These would make the vault useful for systems administration and software development without requiring infrastructure credentials to be forced into generic login records.

2.5 Personal and identity information

Field	Special behavior
Full name	Identity autofill
Given name	Form autofill
Middle name	Form autofill
Family name	Form autofill
Preferred name	Identity presentation
Name prefix	Title selection
Name suffix	Suffix selection
Email address	Validation and compose action
Telephone number	International formatting and dial action
Address	Structured postal address
Street address	Form autofill
City	Address component
State or province	Regional selection
Postal code	Country-aware validation
Country	ISO country selection
Nationality	Country selection
Language	Language selection
Birth date	Date picker
Government identifier	Configurable masking and validation
Social Security number	Masked identifier
Tax identifier	Jurisdiction-specific formatting
Passport number	Identifier
Driver license number	Identifier
Membership number	Identifier
Employee number	Identifier
Signature	Encrypted image or vector representation
Photograph	Encrypted image
Emergency contact	Related identity record

2.6 Financial fields

Field	Special behavior
Currency amount	Decimal and ISO currency code
Currency	ISO currency selection
Credit card number	Masking and checksum validation
Debit card number	Masking and checksum validation
Cardholder name	Payment form autofill
Card verification code	Restricted secret field
Card expiration	Month/year input
Card issuer	Text or relationship
Bank account number	Masked identifier
Routing number	Regional validation
IBAN	IBAN validation
SWIFT/BIC	Bank identifier validation
Sort code	Regional formatting
Cryptocurrency amount	High-precision decimal
Percentage	Percentage input
Interest rate	Percentage formatting
Recurring cost	Currency amount and billing interval
Financial institution	Related organization record

2.7 Dates, durations and lifecycle

Field	Editing interface
Date	Calendar picker
Time	Time picker
Date and time	Combined picker
Timestamp	Timezone-aware timestamp
Month and year	Expiration-style picker
Year	Numeric or dropdown selection
Date range	Start and end date
Time range	Start and end time
Duration	Days, hours, minutes and seconds
Timezone	IANA timezone picker
Recurrence	Recurrence-rule builder
Expiration date	Date picker with expiry alerts
Renewal date	Date picker with reminders
Rotation interval	Duration and scheduling controls
Reminder	Scheduled notification configuration
Countdown	Derived time-until-event display

2.8 Selection, classification and measurement

These fields draw most directly from Directus. They allow records to contain structured information beyond credentials.

Field	Editing interface
Single choice	Dropdown
Multiple choice	Multi-select dropdown
Radio selection	Radio buttons
Checkbox selection	Checkbox group
Hierarchical selection	Tree selector
Single choice cards	Selectable visual cards
Multiple choice cards	Multi-select visual cards
Tags	Tokenized tag editor
Status	Colored dropdown
Priority	Ordered choice selector
Category	Collection or taxonomy selector
Slider	Numeric range slider
Range	Dual-handle slider
Rating	Stars or configurable symbols
Score	Numeric score
Percentage	Numeric input or slider
Progress	Progress indicator with editable value
Severity	Ordered severity scale
Risk level	Configurable risk classification
Measurement	Numeric value and unit
Weight	Unit-aware numeric input
Length	Unit-aware numeric input
Temperature	Unit-aware numeric input
Storage capacity	Byte-size input
Bandwidth	Data-rate input
Color	RGB, HSL, HEX or RGBA picker
Icon	Searchable icon library
Emoji	Emoji picker

For example, an infrastructure collection could have a manually assigned risk rating, an environment classification, a maintenance status and a credential rotation interval.

Example: infrastructure record

Custom field interfacesEnvironment

Dev

Staging

Production

Risk rating

Exposure score

65/100

Security remediation

75

%

2.9 Geographic fields

Field	Function
Coordinates	Latitude and longitude
Location	Map location picker
Geographic point	Individual spatial point
Geographic path	Ordered geographic coordinates
Geographic polygon	Geographic boundary
Geographic collection	Multiple spatial objects
Geohash	Encoded geographic location
Plus Code	Open Location Code
Elevation	Numeric elevation with units

These would be useful for storing information about properties, equipment, physical assets, travel and infrastructure.

Mapping should support offline rendering or an explicitly authorized external map provider. Sensitive location data must not be sent to a third party automatically.

2.10 Files and multimedia

Field	Function
File	Individual encrypted attachment
Multiple files	Attachment collection
Image	Image preview
Image gallery	Multiple images
Photograph	Camera capture and storage
PDF	Local document viewer
Document	General document storage
Audio	Encrypted recording and playback
Video	Encrypted video storage
Voice note	Audio capture
Drawing	Freehand drawing
Signature	Signature capture
Screenshot	Image capture and annotation
Document scan	Camera-based document scanning
OCR text	Locally extracted document text
Barcode	Encoded barcode data
QR code	Scan, decode and generate QR codes
Digital certificate file	Certificate parsing and inspection
Configuration file	Structured text preview
Archive	Encrypted compressed attachment
Binary object	Arbitrary binary data

Each attachment should have independent encryption metadata, filename, content type, size, integrity information and revision history.

2.11 Relational fields

This is one of the most important additions relative to conventional password managers.

Relationship	Example
Record reference	Login references an identity
One-to-one	Server references its primary SSH key
Many-to-one	Multiple accounts belong to one organization
One-to-many	Organization has multiple accounts
Many-to-many	Servers use multiple credentials
Polymorphic reference	Project references any record type
Self-reference	Record references another record in its collection
Parent-child	Hierarchical record organization
Credential reference	Reusable secret referenced by multiple records
Attachment reference	One document associated with multiple records
Reverse relationship	Automatically show referencing records
Field reference	Reference an individual value in another record
Lookup	Display a value from a related record
Rollup	Aggregate information from related records

Instead of duplicating SSH private keys into every server record, one SSH key record could be associated with all applicable servers.

One credential, multiple references. Rotating the stored credential updates its references, but changing the authorized keys on remote servers remains a separate operation.

Relationships must respect vault encryption boundaries and must never implicitly grant access to a credential in another vault.

2.12 Composite and repeatable fields

Field	Function
Field group	Nested collection of fields
Repeater	Repeatable structured objects
Repeating section	Repeatable form sections
Dynamic object	User-defined nested schema
Dictionary	Arbitrary named properties
Content builder	Ordered heterogeneous components
Table	Embedded editable data table
Checklist	Items with completion states
Ordered list	Rearrangeable items
Unordered list	Arbitrary list
Tree	Nested hierarchy
Matrix	Rows and columns of structured values
Variant	Different schemas based on a selected type

For example, an email account record could contain a repeatable section for mail servers. Each server could have its own protocol, hostname, port, TLS configuration, username and credential reference.

2.13 Calculated and virtual fields

These are derived from other data rather than entered manually.

Field	Function
Formula	Evaluate a restricted expression
Concatenation	Combine existing fields
Conditional value	Value based on other fields
Lookup	Retrieve related record value
Count	Count related records
Sum	Aggregate numeric fields
Average	Average numeric values
Minimum	Minimum value
Maximum	Maximum value
Age	Time since a date
Days until expiry	Time remaining before expiration
Password strength	Locally evaluated strength estimate
Password reuse	Locally calculated reuse indicator
Breach status	Known credential exposure status
Credential age	Time since last rotation
Security score	Configurable security assessment
Completion percentage	Percentage of required fields completed
Generated identifier	Automatically generated identifier
Generated URL	URL assembled from configured fields
Generated QR code	QR derived from stored data
Record title	Title generated from a display template

Formulas should use a restricted expression language, not arbitrary JavaScript, Python or shell execution.

3. Field interfaces and display components

Like Directus, the system should distinguish the stored value from its editing interface and its read-only display.

For example, an integer could be edited with a number input or slider, then displayed as a rating, progress bar or colored status.

Available editing interfaces

Category	Interfaces
Text	Input, textarea, autocomplete, masked input, rich text, Markdown, code editor
Numbers	Numeric input, spinner, slider, dual slider, dial
Selection	Dropdown, radio, checkbox, cards, multi-select, tree
Credentials	Password editor, generator, OTP editor, passkey management, key import
Date and time	Calendar, time picker, range picker, recurrence editor
Media	Upload, drag-and-drop, camera, scanner, file browser
Visual	Color picker, icon picker, emoji picker, signature canvas
Geographic	Map picker, coordinate editor
Structured	JSON editor, key-value editor, repeater, embedded table
Relationships	Record picker, searchable dropdown, relation table, tree
Read-only	Generated values, computed values, referenced values

Available display components

Display	Behavior
Raw value	Unformatted data
Formatted text	Customized textual representation
Concealed value	Masked secret
Password strength	Strength meter
Large type	Enlarged credential with character positions
Countdown OTP	OTP with remaining validity period
Passkey status	Credential and relying-party information
Hyperlink	Clickable URL
Email link	Compose email action
Telephone link	Dial action
Badge	Colored status label
Tag list	Multiple labels
Boolean	True/false indicator
Rating	Stars or symbols
Progress bar	Numeric progress
Gauge	Numeric range visualization
Percentage	Formatted percentage
Currency	Localized monetary value
Relative date	Time relative to current date
Countdown	Remaining time
Expiry status	Active, approaching expiry or expired
Color swatch	Visual color representation
Avatar	Identity image
Image thumbnail	Media preview
Gallery	Multiple media previews
QR code	Encoded value
Barcode	Encoded identifier
Map	Geographic visualization
Related record	Linked record preview
Related record count	Number of associated records
JSON tree	Expandable structured data
Code block	Syntax-highlighted text
Certificate summary	Certificate issuer, subject and validity
Fingerprint	Formatted cryptographic fingerprint
Diff	Comparison of record revisions
Sparkline	Small time-series chart
Chart	Derived data visualization

A display component must not be able to override the underlying field’s access policy. For instance, selecting a QR code display for a secret must not bypass its concealment or reauthentication requirements.

4. Built-in record templates

The application should ship with extensive templates while allowing every template to be modified, cloned or replaced. No record category should be hardcoded into the physical database.

4.1 Authentication and access

Template	Default fields
Login	Username, password, websites, OTP, passkeys, recovery codes, security questions
Password	Password, service, purpose, rotation date
Passkey	Relying party, credential ID, user handle, key material, creation date
Two-factor authentication	Account, issuer, secret, algorithm, digits, period or counter
Security key	Manufacturer, model, device identifier, registration records
Recovery credentials	Account, recovery codes, recovery instructions
SSO account	Provider, account, tenant, login URL, identity reference
Application password	Application, account, credential, scope, expiration
API credential	Service, endpoint, key, secret, scopes, expiration
OAuth application	Client ID, client secret, redirect URIs, scopes, token endpoint
Access token	Token, issuer, audience, scopes, issued date, expiration
Physical access	Location, access code, access instructions, expiration
Digital access pass	Issuer, identifier, QR code, validity period

4.2 Infrastructure and software development

Template	Default fields
Server	Hostname, IP addresses, OS, environment, SSH references, administrator credentials
Database	Engine, hostname, port, database, username, credential, TLS options
SSH key	Private key, public key, fingerprint, algorithm, passphrase
SSH connection	Host, username, port, key reference, jump host
SSL/TLS certificate	Certificate, private key, chain, issuer, domains, expiration
GPG/PGP key	Public key, private key, fingerprint, identity, expiration
Cloud account	Provider, account ID, credentials, console URL, associated resources
IAM service account	Principal, credentials, permissions, scopes, expiration
VPN	Provider, endpoint, profile, username, secret, certificates
Wireless network	SSID, security protocol, password, router reference
Router	Management URL, credentials, IP, MAC, firmware, network references
DNS configuration	Domain, provider, nameservers, records, credentials
Domain registration	Registrar, domain, account, renewal date, transfer code
Hosting account	Provider, project, account, credentials, endpoints
Git repository	Repository URL, account, deploy keys, access tokens
Container registry	Registry URL, account, credential, namespace
CI/CD configuration	Platform, project, credentials, deployment secrets
Environment configuration	Environment, key-value pairs, secret references
Software license	Product, version, license key, seats, purchaser, expiration
Hardware license	Device, identifier, activation key, manufacturer
Backup configuration	Destination, credentials, encryption key, retention
Encryption key	Algorithm, key, fingerprint, usage, lifecycle metadata
Webhook	Endpoint, signing secret, event types, authentication
Infrastructure asset	Manufacturer, model, serial number, location, related credentials

4.3 Financial and commercial

Template	Default fields
Credit card	Cardholder, number, expiration, verification code, PIN, issuer
Debit card	Cardholder, number, expiration, verification code, PIN, account
Bank account	Institution, account type, account number, routing number, IBAN, SWIFT
Investment account	Institution, account number, beneficiaries, login reference
Retirement account	Provider, account identifier, beneficiaries
Cryptocurrency wallet	Network, addresses, private keys, recovery phrase, derivation paths
Cryptocurrency exchange	Exchange, account, credentials, API credentials
Insurance policy	Provider, policy number, coverage, premium, dates, documents
Tax record	Jurisdiction, year, identifier, documents
Invoice	Vendor, amount, date, due date, reference, attachments
Receipt	Merchant, purchase date, amount, warranty reference
Subscription	Provider, cost, interval, renewal date, account reference
Gift card	Merchant, card number, PIN, balance, expiry
Reward program	Program, membership number, PIN, points
Financial agreement	Parties, reference, dates, amount, document

4.4 Identity and personal documents

Template	Default fields
Identity	Names, addresses, telephone numbers, email addresses, birth date
Contact	Name, organization, contact details, relationship
Passport	Name, number, nationality, issuer, dates, document image
Driver license	Name, identifier, jurisdiction, class, dates
National identity card	Name, identifier, issuing authority, dates
Social Security record	Name, identifier, document
Tax identifier	Name, identifier, jurisdiction
Birth certificate	Name, birth date, registration number, authority, document
Marriage certificate	Parties, date, jurisdiction, document
Immigration document	Document type, identifier, country, dates, attachments
Visa	Country, visa type, identifier, validity, conditions
Membership	Organization, member name, ID, PIN, expiration
Professional license	Profession, issuing authority, license number, expiration
Outdoor license	Jurisdiction, activity, restrictions, quotas, dates
Educational record	Institution, qualification, dates, documents
Employment record	Employer, employee number, contacts, documents
Emergency contact	Identity reference, relationship, contact details
Digital identity	Provider, identifier, verification documents

4.5 Medical and household

Template	Default fields
Medical record	Provider, date, reason, notes, attachments
Health insurance	Provider, policy, member ID, group number, contacts
Prescription	Medication, dosage, provider, pharmacy, dates
Vaccination record	Vaccine, date, provider, certificate
Medical device	Manufacturer, model, serial number, documentation
Pet record	Name, species, microchip ID, veterinarian, medical records
Property	Address, ownership records, contacts, access records
Vehicle	Manufacturer, model, VIN, registration, insurance, documents
Appliance	Manufacturer, model, serial number, purchase date, warranty
Warranty	Product, provider, coverage, purchase date, expiration
Home security	System, management URL, codes, emergency contacts
Utility account	Provider, account number, service address, login reference
Travel reservation	Provider, booking reference, dates, traveler, documents
Safe or lock	Location, combination, instructions
Estate planning	Document, parties, relevant contacts, instructions

4.6 General-purpose information

Template	Default fields
Secure note	Title, Markdown content, attachments
Document	Title, file, description, dates
Organization	Name, website, contacts, related records
Project	Name, status, dates, notes, infrastructure references
Asset	Name, category, serial number, value, location
Inventory	Item, quantity, location, purchase information
Bookmark	URL, title, description, tags
Checklist	Repeatable tasks, completion status
Journal entry	Date, content, attachments
Knowledge entry	Structured content, references, tags
Configuration	Named configuration values and files
Custom record	User-defined fields and relationships

Every template should be versioned and provided as a declarative schema. Users should be able to export a template without exporting the records created from it.

Additional compatibility templates should include email accounts, instant messaging accounts, standalone addresses, form-fill profiles, telephone accounts, remote desktop connections and vendor records.

LastPass has historically supported custom secure-note templates, so customizable templates alone would not differentiate this application. The meaningful improvements would be relational modeling, richer field interfaces, computed values, schema versioning and independently configurable field behavior. The LastPass Blog +3

5. Directus-style schema builder

The schema builder should be a primary application feature, not an obscure administrative setting.

5.1 Field definition properties

Every field definition should support the following configuration.

Property	Purpose
ID	Immutable internal identifier
Key	Machine-readable field name
Label	Human-readable field name
Description	Explanation of the field
Help text	Instructions for entering data
Placeholder	Example input
Storage type	Underlying logical representation
Semantic type	Meaning and specialized behavior
Interface	Editing component
Interface options	Component-specific configuration
Display	Read-only presentation
Display options	Formatting configuration
Default value	Initial value
Default expression	Dynamically generated initial value
Required	Whether a value must be supplied
Nullable	Whether the field permits null
Unique	Uniqueness within a configured scope
Repeatable	Whether multiple instances are allowed
Minimum occurrences	Minimum number of instances
Maximum occurrences	Maximum number of instances
Read-only	Prevent normal editing
Hidden	Exclude from normal presentation
Searchable	Include in authorized local search
Sortable	Allow record sorting
Filterable	Allow record filtering
Exportable	Permit ordinary export
Copyable	Permit clipboard access
Autofill enabled	Permit platform autofill
Autofill role	Username, password, address, etc.
Generator	Associated value generator
Sensitivity	Classification of the value
Concealed	Mask the default display
Reauthentication	Require additional authentication
Clipboard timeout	Retention period for copied data
History enabled	Preserve previous values
History retention	Limit historical value retention
Expiration policy	Credential expiration configuration
Validation	Declarative validation rules
Validation message	Custom validation failure message
Conditions	Rules governing field behavior
Width	Layout width
Position	Ordering within a section
Section	Parent field group
Icon	Visual field identifier
Color	Presentation color
Actions	Allowed field operations
Relationship	Associated collection or record
Schema version	Definition revision
Deprecated	Whether the field is being retired

Settings such as copy restrictions and export restrictions are application-level controls. They cannot guarantee that someone authorized to read a secret will never reproduce it elsewhere.

5.2 Example field builder

Configure field

Field label

Storage typeInteger

InterfaceSlider

DisplayStar rating

Required field

Conceal stored value

Require reauthentication

Live display preview

Credential risk *

Copy field definition

5.3 Validation rules

The schema builder should support:

Validation	Example
Minimum length	Password must contain at least 16 characters
Maximum length	Identifier cannot exceed 32 characters
Minimum value	Port must be at least 1
Maximum value	Port cannot exceed 65535
Numeric precision	Currency uses two decimal places
Regular expression	Custom license key format
Allowed values	Production, staging, development
Disallowed values	Reject known placeholder passwords
Format validation	Email, URL, IP, UUID, IBAN
Checksum validation	Credit card or identifier checksum
Date comparison	Expiration must follow issuance
Cross-field comparison	Confirmation values must match
Conditional requirement	Require certificate when TLS is enabled
Relationship constraint	Referenced record must exist
Cardinality	Require at least one recovery method
File size	Maximum attachment size
File type	Restrict attachments to accepted formats
JSON Schema	Validate nested structured objects
Custom expression	Restricted local validation expression

5.4 Conditional logic

Fields and sections should support a declarative rules engine.

Condition	Result
Authentication method is password	Show password field
Authentication method is SSH key	Show SSH key reference
MFA is enabled	Require a second-factor configuration
Database engine is PostgreSQL	Default port to 5432
TLS is enabled	Show certificate configuration
Credential has expired	Display an expiration warning
Record is archived	Make selected fields read-only
Account type is business	Display organization section
Password has been reused	Display security warning

Conditional presentation rules must never weaken mandatory security policies.

5.5 Form layout components

These are virtual fields that do not store credential values.

Component	Function
Header	Section heading
Description	Explanatory text
Divider	Visual separation
Notice	Informational message
Warning	Security or configuration warning
Spacer	Layout spacing
Accordion	Expandable section
Tabs	Tabbed sections
Columns	Multi-column layout
Card	Group related fields
Fieldset	Semantic field grouping
Repeating section	Dynamically added sections
Conditional section	Section displayed according to rules
Action button	Authorized operation
Related records panel	Display associated records
History panel	Display available revisions
Security panel	Display security findings

6. Record organization and views

Categories, collections, folders and tags should be distinct concepts.

Concept	Purpose
Vault	Encryption and access boundary
Collection	Defines the logical structure of records
Template	Reusable record-creation configuration
Folder	Hierarchical organization
Tag	Flexible many-to-many classification
Smart folder	Saved dynamic filter
Favorite	User-defined quick access
Pin	Fixed placement in a view
Archive	Inactive but retained records
Trash	Recoverable deleted records
Workspace	Group of related vaults and views

A server record might belong to the Servers collection, be stored in the Infrastructure vault, appear in the Production folder and have AWS, Linux and Critical tags.

Collection layouts

Table

Configurable rows and columns

List

Traditional password manager view

Gallery

Documents, identities and media

Kanban

Credential lifecycle and status

Calendar

Renewals, expiration and rotation

Relationship graph

Accounts, credentials and assets

Tree

Hierarchical relationships

Map

Properties and physical assets

Timeline

Record changes and lifecycle events

Dashboard

Custom metrics and security findings

Every view should support configurable columns, filters, sorting, grouping, search and display templates. All processing involving sensitive data should occur within an authorized, unlocked client.

7. Field actions and integrations

Codebook’s Secret Agent Action provides a useful precedent for configurable sequences of credential-entry operations. This concept could be extended through a restricted action system. Using Your Passwords

Action	Function
Copy	Copy an authorized value
Reveal	Temporarily reveal a concealed value
Magnify	Display a credential in large characters
Generate	Generate a replacement value
Regenerate	Generate another candidate value
Autofill	Insert into an authorized form
Auto-type	Execute an approved input sequence
Open URL	Launch an approved URL
Open application	Launch an associated application
Compose email	Open an email client
Dial telephone	Open a telephone application
Generate OTP	Calculate an authentication code
Authenticate with passkey	Perform a WebAuthn operation
SSH authenticate	Sign an SSH authentication challenge
Sign data	Perform an approved cryptographic operation
Verify signature	Verify cryptographic integrity
Generate QR	Produce a local QR code
Scan QR	Decode QR content locally
Decode JWT	Inspect token claims locally
Inspect certificate	Display certificate information
Connect	Launch an approved connection profile
Export configuration	Generate an authorized configuration file
Rotate credential	Initiate an approved provider-specific rotation
Mark recovery code used	Update recovery-code status
Create related record	Create a new record from a relationship
Duplicate record	Clone a record with configurable secret handling
Restore revision	Restore a previous value
Share	Create an encrypted share
Schedule reminder	Configure a local notification

External actions should be allowlisted, context-bound and subject to confirmation where appropriate. Imported templates must not silently acquire permission to execute commands or transmit secrets.

8. Physical database architecture

The most practical implementation would use a fixed relational database structure with dynamic, versioned record definitions.

For local storage, SQLCipher is a reasonable candidate. Codebook already uses SQLCipher as its encrypted database engine. Zetetic

8.1 Core data tables

Table	Principal attributes
accounts	ID, identity metadata, status
devices	Account ID, device ID, public key, trust status
vaults	ID, owner, encrypted metadata, key version
vault_memberships	Vault ID, principal ID, role
vault_keys	Vault ID, key version, wrapped key material
key_envelopes	Recipient, key reference, wrapped key
collections	ID, vault ID, encrypted metadata, current schema
schemas	ID, collection ID, version, encrypted definition
templates	ID, version, encrypted template definition
field_types	Type identifier, codec version, capabilities
field_definitions	ID, schema ID, encrypted field configuration
section_definitions	ID, schema ID, encrypted layout configuration
records	ID, vault ID, revision, encrypted payload
record_revisions	Record ID, revision ID, encrypted snapshot
relationships	ID, encrypted relationship payload
attachments	ID, record reference, encrypted attachment metadata
attachment_chunks	Attachment ID, sequence, encrypted content
folders	ID, encrypted name and parent reference
folder_records	Encrypted folder membership
tags	ID, encrypted label and presentation
record_tags	Encrypted record-tag association
views	ID, encrypted view configuration
favorites	Account and record preferences
actions	Encrypted declarative action definitions
automations	Encrypted rules and schedules

These are logical attributes, not a requirement to expose every listed attribute in plaintext SQL columns. Relationship identifiers, record names and schema metadata can reveal sensitive information and should be encrypted where possible.

8.2 Credential-specific entities

Some credential types require specialized storage and behavior.

Entity	Required information
Password history	Previous encrypted values, change dates
Passkey	Relying-party ID, credential ID, user handle, algorithm, key material, applicable authenticator state
TOTP	Secret, algorithm, digit count, period, issuer
HOTP	Secret, algorithm, digit count, synchronized counter
Recovery code	Encrypted code, usage state
Autofill binding	Record reference, origin, field role, form identifier
SSH key	Key format, encrypted private key, public key, algorithm
Certificate	Encoded certificate, parsed attributes, associated key reference
Generator profile	Generation rules, exclusions, length
Credential policy	Strength, lifecycle and access requirements

These entities can be represented using typed encrypted payloads rather than separate physical SQL tables unless a specific implementation requires dedicated storage.

8.3 Operational tables

Table	Responsibility
sync_operations	Encrypted synchronization events
sync_cursors	Device synchronization progress
conflicts	Unresolved concurrent changes
tombstones	Deletion propagation
schema_migrations	Schema revision transitions
security_findings	Locally generated security findings
security_exceptions	User-approved finding exceptions
reminders	Expiration and renewal notifications
audit_events	Security-relevant application events
share_grants	Encrypted sharing configuration
emergency_grants	Emergency access policies
backup_manifests	Backup integrity and version metadata
import_sessions	Import progress and validation
import_mappings	External field and template mappings
preferences	Application and device preferences
extension_manifests	Approved extension capabilities

8.4 Storage strategy

There are three plausible strategies for dynamic fields.

Architecture	Advantages	Disadvantages
Dynamic SQL tables	Traditional SQL querying and typing	Complicated schema synchronization and migrations
Entity-attribute-value (EAV)	Highly flexible individual fields	Complex queries and integrity constraints
Encrypted structured documents	Flexible records, straightforward synchronization and confidentiality	Requires client-side filtering and schema validation

Recommended: a hybrid relational and encrypted-document architecture.

Use relational tables for object identity, encrypted payload management, key envelopes, synchronization and revision management. Store dynamic record values inside structured, authenticated encrypted documents.

Avoid creating a new physical SQL table every time a user creates a collection.

This gives the application Directus-like flexibility without requiring the database server to understand the contents of personal records.

9. Example schema definition

A custom Server collection could have a declarative definition resembling the following.

{

  "schema_id": "server",

  "version": 1,

  "name": "Server",

  "icon": "server",

  "display_template": "{hostname}",

  "sections": [

    {

      "key": "general",

      "label": "General"

    },

    {

      "key": "authentication",

      "label": "Authentication"

    }

  ],

  "fields": [

    {

      "key": "hostname",

      "type": "string",

      "semantic_type": "hostname",

      "interface": "input",

      "required": true,

      "section": "general"

    },

    {

      "key": "environment",

      "type": "string",

      "interface": "select",

      "display": "badge",

      "options": {

        "choices": [

          "development",

          "staging",

          "production"

        ]

      }

    },

    {

      "key": "port",

      "type": "integer",

      "default": 22,

      "validation": {

        "min": 1,

        "max": 65535

      }

    },

    {

      "key": "authentication_method",

      "type": "string",

      "interface": "radio",

      "options": {

        "choices": [

          "password",

          "ssh_key"

        ]

      }

    },

    {

      "key": "password",

      "type": "string",

      "semantic_type": "password",

      "interface": "password",

      "display": "concealed",

      "sensitivity": "secret",

      "reauthentication": true,

      "conditions": {

        "visible_when": {

          "authentication_method": "password"

        },

        "required_when": {

          "authentication_method": "password"

        }

      }

    },

    {

      "key": "ssh_key",

      "type": "reference",

      "interface": "record_picker",

      "relationship": {

        "collection": "ssh_keys",

        "cardinality": "many_to_one"

      },

      "conditions": {

        "visible_when": {

          "authentication_method": "ssh_key"

        }

      }

    },

    {

      "key": "risk",

      "type": "integer",

      "interface": "slider",

      "display": "rating",

      "options": {

        "min": 1,

        "max": 5

      }

    },

    {

      "key": "rotation_due",

      "type": "date",

      "interface": "date_picker",

      "display": "countdown"

    }

  ]

}

A record created from this schema would store field values associated with stable field identifiers.

The following illustrates its decrypted logical representation, not the format that should be persisted unencrypted.

{

  "id": "record-uuid",

  "schema_id": "server",

  "schema_version": 1,

  "revision": 7,

  "values": {

    "hostname": "web-01.example.com",

    "environment": "production",

    "port": 22,

    "authentication_method": "ssh_key",

    "ssh_key": {

      "record_id": "ssh-key-record-uuid"

    },

    "risk": 4,

    "rotation_due": "2027-03-01"

  },

  "custom_fields": [],

  "attachments": [],

  "tags": [

    "production",

    "linux"

  ]

}

The actual persistence layer would store an authenticated encrypted representation of this payload.

10. Encryption and security architecture

The flexible data modeling system must be designed around encryption from the beginning. Implementing a normal database application and adding encryption afterward would expose too many data paths.

10.1 Key hierarchy

Conceptual key hierarchy. Shared vaults receive separately wrapped keys for authorized recipients.

10.2 Cryptographic requirements

Component	Recommended approach
Master passphrase derivation	Argon2id with device-benchmarked parameters
Vault encryption	AES-256-GCM or XChaCha20-Poly1305
Root key	Cryptographically random 256-bit key
Vault keys	Independent randomly generated keys
Record encryption	Authenticated encryption with domain separation
File encryption	Authenticated chunked encryption
Key derivation	HKDF with explicit domain separation
Local database	SQLCipher or equivalent audited implementation
Device key storage	Keychain, Secure Enclave, TPM or Android Keystore where supported
Sharing	Reviewed public-key encryption protocol
Random generation	Operating-system cryptographic RNG
Algorithm migration	Versioned encryption envelopes
Key rotation	Versioned keys and managed re-encryption
Integrity	Authenticated ciphertext and validated object context
Memory protection	Minimize decrypted secret lifetime and copies

The master passphrase used to unlock the vault is different from the passwords stored inside it. The former participates in a password-based key derivation process; the latter must be reversibly encrypted because the application needs to retrieve them for autofill. OWASP Cheat Sheet Series +1

SQLCipher alone would not provide end-to-end encrypted synchronization. Application-level encryption is still necessary for records and attachments transmitted to or stored on a synchronization server.

10.3 Field sensitivity classifications

Classification	Example	Default behavior
General	Record description	Visible while unlocked
Private	Email or personal address	Restricted external transmission
Confidential	Financial account number	Partially masked
Secret	Password or API key	Concealed
Highly restricted	Cryptocurrency recovery phrase	Reauthentication before reveal
Operation-only	Non-exportable signing key	Authorized signing without raw-key export

All classifications should be encrypted at rest, including General.

Sensitivity classification governs handling after decryption. It does not automatically create a separate cryptographic access boundary. Actual isolation requires separate keys or a protected signing mechanism.

10.4 Application security controls

Feature	Requirement
Automatic locking	Configurable inactivity timeout
Device locking	Lock vault when OS session locks
Biometric unlocking	Use platform-protected key material
Reauthentication	Before sensitive operations
Clipboard protection	Clear copied secrets after configurable interval
Screen capture protection	Where the operating system supports it
Memory cleanup	Best-effort clearing of sensitive buffers
Secure logging	Never log credential values
Crash reporting	Exclude decrypted records and keys
Offline access	Fully functional local vault
Domain verification	Strict credential-origin matching
Autofill protection	Prevent filling into unrelated or unauthorized origins
External requests	No implicit transmission of vault contents
Update integrity	Signed application updates
Backup encryption	Client-side encrypted backups
Recovery	Explicit recovery keys or trusted recovery arrangements
Device revocation	Prevent future authorized synchronization
Tamper detection	Reject invalid encrypted records
Rollback detection	Detect unauthorized replay of older revisions
Dependency security	Audit cryptographic and parsing dependencies

Device revocation cannot erase secrets already copied or decrypted on a revoked device. Sharing and permission changes have the same limitation.

11. Autofill and credential intelligence

A conventional password manager often relies on predefined record categories to determine what can be filled. A schema-driven password manager should instead use semantic field roles.

Autofill roles

Role	Example
username	Account username
email	Login email address
current-password	Existing password
new-password	Generated replacement password
one-time-code	TOTP code
security-answer	Recovery question answer
given-name	First name
family-name	Last name
organization	Company name
street-address	Postal address
address-level1	State or province
address-level2	City
postal-code	ZIP or postal code
country	Country
tel	Telephone
bday	Birth date
cc-name	Cardholder name
cc-number	Card number
cc-exp	Card expiration
cc-csc	Card verification code
custom	Explicitly bound form field

URL matching rules

A credential should support several independently configured website associations.

Match mode	Behavior
Exact URL	Match complete URL
Exact origin	Match scheme, hostname and port
Exact hostname	Match specific hostname
Registered domain	Match approved domain and eligible subdomains
Path prefix	Match configured URL path within an approved origin
Custom pattern	Restricted matching expression
Application identifier	Match native application identity
Never autofill	Store without automatic filling

Passkeys must follow their protocol-defined relying-party restrictions independently of password URL matching rules.

Custom autofill patterns must not override mandatory phishing protections.

Credential integrations

Integration	Function
Browser extension	Credential saving and form filling
iOS credential provider	Native password and passkey autofill
Android Credential Manager	Native credential integration
macOS desktop integration	Quick access and supported autofill
Windows desktop integration	Quick access and supported autofill
Linux desktop integration	Quick access and authorized auto-type
SSH agent	Authentication without exposing private keys
CLI	Authorized local credential retrieval
Local SDK	Programmatic credential access
Secret references	Resolve placeholders at runtime
Environment injection	Supply secrets to an authorized child process
IDE integration	Controlled access to development credentials
MCP integration	Restricted agent-mediated operations

For MCP and other LLM integrations, the default should be operation-based access rather than unrestricted vault retrieval. An agent could request an authorized API operation without receiving the API key in its prompt context.

12. Security dashboard

A dashboard should incorporate the security monitoring available in existing password managers while allowing rules to be extended across custom schemas. LastPass already provides weak-password, reuse and breach-related assessments. LastPass +1

Vault security overview

Illustrative dashboard using fictional data

87%

Security assessment score

Based on configured local security rules

Compromised credentials

2

Reused passwords

8

Weak passwords

5

Missing MFA

14

Expiring certificates

3

Expired API tokens

4

Overdue key rotation

7

Security finding types

Finding	Detection
Weak password	Local password strength estimation
Reused password	Authorized local comparison
Compromised password	Privacy-preserving breach lookup
Compromised email	Explicitly enabled breach monitoring
Old password	Age compared with configured policy
Missing MFA	Known capability or recorded configuration
Missing passkey	Known capability or recorded configuration
Expiring credential	Expiration date approaching
Expired credential	Expiration date passed
Overdue rotation	User-defined rotation policy
Expiring certificate	Certificate validity period
Weak cryptographic key	Algorithm and key-size assessment
Insecure URL	Plain HTTP or another prohibited scheme
Duplicate record	Locally identified probable duplicate
Unused credential	Available local usage history
Orphaned secret	No active record references
Broken relationship	Referenced record missing
Invalid field	Schema validation failure
Excessive token scope	Known scope-policy violation
Missing recovery information	Required recovery information absent
Unsupported schema version	Record requires migration
Untrusted device	Device trust-policy violation

Password age should be evaluated against an explicit policy, not treated as proof that a password has become insecure merely because it is old.

13. Synchronization, sharing and recovery

Synchronization

The synchronization engine should support both hosted and self-hosted operation.

Feature	Requirement
Local-first	Local storage is fully usable offline
End-to-end encryption	Server cannot decrypt vault contents
Incremental sync	Transfer changed encrypted objects
Multi-device sync	Support concurrent authorized clients
Manual sync	User-initiated synchronization
Conflict detection	Detect concurrent record modifications
Conflict resolution	Preserve and reconcile competing changes
Schema synchronization	Synchronize custom types and templates
Attachment synchronization	Resume interrupted encrypted transfers
Deletion propagation	Use authenticated tombstones
Revision history	Preserve configurable previous versions
Integrity checking	Validate received ciphertext
Recovery	Restore encrypted backups

Potential synchronization transports include a dedicated hosted service, a self-hosted server, WebDAV, S3-compatible storage or direct device synchronization. All transports should operate on encrypted objects.

HOTP counter updates and single-use recovery-code states require special conflict handling because ordinary last-write-wins synchronization could produce incorrect results.

Sharing and emergency access

Feature	Requirement
Shared vaults	Independent shared encryption keys
Record sharing	Separately encrypted record grants
Temporary sharing	Expiration-aware share access
Recipient-specific sharing	Encrypt for identified recipients
Link sharing	Separately encrypted, revocable shares
Read-only sharing	Application-level editing restrictions
Field-selective sharing	Share only explicitly selected fields
Emergency access	Trusted recipient with approval or delay policy
Digital inheritance	Designated records and recipients
Access revocation	Prevent subsequent authorized retrieval
Access history	Record supported sharing events
Key rotation	Update shared keys where required

Field-selective sharing should create a distinct encrypted projection containing only authorized fields. Merely hiding fields in the recipient’s interface would be insufficient.

14. Import, export and interoperability

A competing password manager should minimize migration friction.

Import formats and sources

Source	Import target
1Password 1PUX	Records, sections, custom fields and supported attachments
1Password CSV	Supported flat credential data
LastPass CSV	Logins, notes and supported custom fields
Codebook exports	Entries, categories, labels and supported values
Bitwarden JSON	Logins, custom fields and structured items
KeePass KDBX	Groups, credentials and supported custom attributes
Apple Passwords exports	Supported credentials and metadata
Google Password Manager CSV	Login credentials
Firefox CSV	Login credentials
Chrome CSV	Login credentials
Dashlane exports	Supported structured records
Proton Pass exports	Supported records and aliases
Enpass exports	Supported records and templates
Generic CSV	User-defined field mapping
Generic JSON	User-defined structural mapping
TOTP provisioning URI	OTP configuration
SSH key files	Key records
PEM/PKCS#12	Certificate and key records
Environment files	Environment variable records
Credential Exchange	Supported interoperable credential exchange formats

Imports should preserve unknown fields as custom fields rather than discarding them.

Passkey migration must use supported credential exchange mechanisms. Ordinary CSV or generic JSON imports should not be assumed to preserve passkeys.

Export formats

Format	Purpose
Native encrypted archive	Complete backup and restoration
Encrypted JSON bundle	Portable records with schemas and metadata
Plaintext JSON	Explicitly authorized interoperability export
CSV	Flat credential migration
Schema JSON	Definitions without record values
Template package	Reusable template distribution
KDBX	Compatible subset of vault records
Environment file	Explicitly selected configuration values
SSH configuration	Approved connection profiles
OTP provisioning URI	Individual OTP configuration
File archive	Explicitly selected decrypted attachments
Printable emergency kit	Selected recovery information

Plaintext exports should require explicit authorization and a clear warning that the resulting data is no longer protected by the vault.

15. Extensibility and plugin architecture

The application should support extension points similar to Directus without giving extensions unrestricted access to decrypted data.

Extension type	Purpose
Field type	New semantic value type
Interface	New editing component
Display	New presentation component
Validator	Additional validation behavior
Generator	Specialized value generation
Template	New predefined collection schema
Layout	Additional collection view
Action	Controlled record operation
Autofill adapter	Additional form or application integration
Importer	New migration format
Exporter	New portable format
Sync provider	Additional encrypted storage transport
Security rule	Additional security assessment
Dashboard widget	Local metric visualization
Credential provider	Protocol-specific credential operations
Integration	Connection to an authorized external service

Each extension should declare a capability manifest that specifies its access to fields, network connections, filesystem, clipboard, credential operations and application APIs.

Prefer declarative extensions. Executable extensions should be isolated, explicitly approved and denied raw secret access by default.

16. Feature parity and competitive differentiation

The following is a proposed capability matrix, not an exhaustive audit of each competitor’s current release.

Capability	Required parity	Proposed advancement
Password storage	Yes	Arbitrary semantic credential types
Custom fields	Yes	Reusable, versioned field definitions
Custom templates	Yes	Full schema builder
Secure notes	Yes	Structured documents and repeaters
Folders and categories	Yes	Collections, folders, tags and smart views
Attachments	Yes	Typed encrypted attachments and relationships
Password generation	Yes	Configurable generators per field
Autofill	Yes	Semantic roles across arbitrary schemas
Passkeys	Yes	Structured credential lifecycle management
OTP generation	Yes	TOTP, HOTP and recovery-code management
SSH agent	Yes	Related keys, servers and connection profiles
Password history	Yes	Field-level and record-level revisions
Security monitoring	Yes	Extensible schema-aware security rules
Sharing	Yes	Cryptographically separated field projections
Emergency access	Yes	Configurable inheritance policies
Synchronization	Yes	Pluggable encrypted synchronization transports
Record relationships	Varies	Full relational modeling
Computed fields	No baseline requirement	Formulas, lookups and rollups
Conditional fields	No baseline requirement	Declarative conditional logic
Collection views	Basic	Tables, graphs, galleries, calendars and dashboards
Schema migration	No baseline requirement	Versioned schema evolution
Custom interfaces	Limited baseline	Independent field editing components
Custom displays	Limited baseline	Independent field display components
Extension ecosystem	Varies	Capability-restricted plugins
Infrastructure management	Partial	Related accounts, keys, servers and environments

17. Recommended implementation stack

For an open, cross-platform application, the following stack would be a reasonable starting point.

Layer	Technology
Core application	Rust
Local database	SQLCipher
Record representation	Versioned JSON or CBOR
Schema validation	JSON Schema plus semantic validators
Desktop application	Tauri
Desktop UI	React and TypeScript
UI components	Schema-driven component registry
Mobile UI	Native platform integrations with shared core
Browser extension	WebExtensions and TypeScript
Cryptography	Established, audited cryptographic libraries
Key derivation	Argon2id
Local IPC	Authenticated platform-specific IPC
CLI	Rust
Synchronization server	Rust or Go
Server metadata database	PostgreSQL
Encrypted object storage	S3-compatible storage
Local search	In-memory or encrypted local index
Formula engine	Restricted, deterministic expression evaluator
Extension isolation	WebAssembly or appropriately isolated processes

The user-facing vault should not require a running PostgreSQL server. PostgreSQL could be used by an optional synchronization service that handles encrypted records and synchronization metadata.

A Rust core would allow substantial portions of the schema engine, cryptographic handling, synchronization and credential parsing to be shared between desktop, mobile and CLI implementations.

18. Development milestones

01

Secure vault core

Encryption, key management, local database, locking and backup.

02

Dynamic data model

Collections, schemas, templates, custom fields, sections and validation.

03

Password manager parity

Login records, password generation, OTP, search, history and imports.

04

Advanced interfaces

Repeaters, relationships, conditional fields, computed values and custom views.

05

Platform integrations

Browser autofill, native credential providers, passkeys and SSH agent.

06

Encrypted synchronization

Multi-device sync, attachments, conflict resolution and schema migration.

07

Sharing and recovery

Shared vaults, emergency access, recovery and encrypted sharing.

08

Extensibility and automation

Restricted extensions, custom actions, integrations and security rules.

09

Security verification

Independent review, penetration testing, cryptographic review and adversarial testing.

Security verification should occur throughout development. The final milestone represents an additional independent review before recommending the application for real credentials.

19. Non-negotiable architectural principles

The following decisions are particularly important to preserve as the application evolves.

1. No hardcoded record categories. Built-in record types are versioned schemas using the same modeling system available to users.

2. Storage, semantics, interface and display are independent. An integer can be a rating, a slider, a score or a progress indicator without changing its storage representation.

3. Every record can have custom fields. Adding a field to an individual record does not require modifying its entire collection.

4. Every field has a stable identity. Renaming or moving fields does not destroy values or relationships.

5. Templates and schemas are portable. Users can distribute definitions without distributing private records.

6. All user-defined content is encrypted. This includes titles, URLs, tags, notes, field labels, relationships, attachments and historical values.

7. The synchronization service cannot decrypt records. Search, filtering, validation and computed fields operate locally.

8. Secrets can be referenced instead of duplicated. Credential relationships are first-class entities.

9. Security policies override presentation settings. A custom display, formula or extension cannot circumvent access restrictions.

10. External access is explicitly authorized. Browser extensions, scripts, plugins and AI agents receive only the capabilities required for their approved operations.

11. Data portability is fundamental. Users retain the ability to export their records, schemas, attachments and supported history.

12. Cloud connectivity is optional. The core password manager functions without an external account or network connection.

Reference documentation

* 1Password item categories⁠￼

* 1Password custom fields⁠￼

* Codebook customizable labels⁠￼

* Codebook data structure⁠￼

* LastPass features⁠￼

* LastPass custom secure-note templates⁠￼

* Directus field interfaces⁠￼

* OWASP cryptographic storage guidelines⁠￼
