# Built-in record types

This reference lists the 104 templates defined by [the built-in catalog](../crates/passcloud-core/src/templates.txt). See [Field types](field-types.md) for each type’s value shape, validation, editor and display defaults, and sensitivity. See [Data model](data-model.md) for how a vault stores records and schemas.

## How to read this catalog

- A **schema** is a reusable definition with a stable ID. A built-in **record type** or **template** is a schema supplied by Passcloud; a user-created collection has its own schema. A **record** is one item that uses a schema, such as one Login for `example.com`. It has its own ID, values, title, and record metadata, and can have additional fields. Sharing a schema definition does not share its records.
- A **field definition** identifies one slot by field ID, with a label, type ID, and any local rules. A **field type** defines the meaning and default handling of its values. For example, Login’s `websites` field uses the `url` type, while Bookmark’s `url` field also uses `url` but is required and takes a single value. An ID like `ssh-connection` can name both a schema and a field type; those are separate catalog entries.
- **Required** means a value is needed to pass record validation. Unmarked fields are optional; a field can appear in a title pattern without being required. A choice list in this catalog limits that field to the stated values. **Shown when** uses an exact value in another field; core validation skips fields whose visibility condition is false. Showing a field does not make it required, clear a previously saved value, or enforce a dependency in the outside service.
- **Repeatable** means the field holds multiple values of its type. A list type such as `multiple-files`, `tags`, `checklist`, or `repeater` already holds a list and does not need the repeat flag. A **link** points to one record; **multiple links** are one reference field with several targets. Targets are schema IDs, not titles or field types. Named targets constrain the record picker and record validation; **any record type** is unrestricted by schema. References point to vault records, not copies of their credentials. A reference type with no template target declaration, such as `financial-institution`, has no schema restriction and the record picker takes one target.
- **Secret override** is a rule on the field definition: it raises the minimum sensitivity to `Secret`. Unmarked fields still inherit the sensitivity of their type. Labels, section headings, group names, and icons organize the editor; they do not change what the value means or enforce external permissions.
- The **title pattern** suggests a title when you leave it blank. It inserts available `{field-id}` values, skips secret fields, uses the first site for URL fields, and can use the titles of linked records. The schema name is the fallback when the pattern yields no usable text. Use an explicit record title if the automatic one would expose something personal. Private or confidential fields are not necessarily excluded from titles.
- **Notes** is an optional `markdown` field automatically appended by the template loader, not a row in the catalog source. It is listed below where present. Secure note and Custom record omit it. The `tags` field on templates that list one is separate from the tags you can assign to any record.

## Examples and limits

- **Login:** Add several websites if one account is used on several sites. `sso-provider` appears when `sign-in` is `SSO`; that does not sign in to the provider. The interactive editor can create a derived password for a new Login with a website when no password was entered. Not all record types have this behavior.
- **Two-factor authentication:** Choose `TOTP` to show the TOTP secret and period, or `HOTP` to show the HOTP secret and counter. The setup URI is a separate field, not required by either choice. See [OTP behavior](field-types.md#credentials) for supported code actions and their limits.
- **Email account:** `servers` is a list of objects with the child fields listed below it. For example, one entry can be for IMAP with TLS and another for SMTP with STARTTLS. The template does not require a particular number of entries or enforce an IMAP/SMTP pairing.
- **Database:** `ca-certificate` is shown for `Verify CA` only in this template, not for `Verify full`. Those values describe the outside connection. Saving the record does not connect to the database or verify its TLS settings.
- **Safe or lock:** The `combination` field is a `pin`, so it accepts ASCII digits and keeps leading zeros. If your lock code includes letters or other characters, use an appropriately concealed custom field instead.

A template is not an integration. Storing a connection, wallet, prescription, passkey, license, or expiry date does not operate the external service, validate an issuer, enroll a credential, or schedule a reminder. Specific actions are documented separately in [Field types](field-types.md) and [Integrations](integrations.md).

## Authentication and access

### Login

Keep a website or app sign-in, its associated sites, and recovery information together.

Schema ID: `login`. Icon: `log-in`. Title pattern: `{websites}`.

- **Username** (`username`): `username`.
- **Password** (`password`): `password`.
- **Websites** (`websites`): `url`. Repeatable.
- **Sign-in method** (`sign-in`): `sign-in-method`. Choices: `Password`, `Passkey`, `SSO`, `OAuth`, `SAML`, `Hardware key`.
- **SSO provider** (`sso-provider`): `sso-provider`. Shown when `sign-in` is `SSO`.
- **One-time password** (`totp`): `totp-secret`.
- **Passkeys** (`passkeys`): `passkey`. Repeatable.

**Section: Recovery**

- **Recovery codes** (`recovery-codes`): `recovery-code-set`.
- **Security questions** (`security-questions`): `security-question`. Repeatable.

**Outside sections**

- **Notes** (`notes`): `markdown`. Added automatically.

### Password

Keep a standalone password when there is no complete account or website entry.

Schema ID: `password`. Icon: `key-round`. Title pattern: `{service}`.

- **Password** (`password`): `password`. Required.
- **Service** (`service`): `short-text`.
- **Purpose** (`purpose`): `short-text`.
- **Rotation date** (`rotation-date`): `date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Passkey

Document a passkey’s relying party, credential identifiers, and any key material supplied by another program.

Schema ID: `passkey`. Icon: `fingerprint`. Title pattern: `{relying-party}`.

- **Relying party** (`relying-party`): `domain`. Required.
- **Credential ID** (`credential-id`): `identifier`.
- **User handle** (`user-handle`): `identifier`.
- **Key material** (`key`): `passkey`.
- **Created** (`created`): `date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Two-factor authentication

Keep a separate time-based (TOTP) or counter-based (HOTP) one-time-code recipe.

Schema ID: `two-factor-authentication`. Icon: `shield-check`. Title pattern: `{issuer} ({account})`.

- **Account** (`account`): `short-text`.
- **Issuer** (`issuer`): `short-text`.
- **Type** (`type`): `single-choice`. Choices: `TOTP`, `HOTP`.
- **Secret** (`secret`): `totp-secret`. Shown when `type` is `TOTP`.
- **Secret** (`hotp-secret`): `hotp-secret`. Shown when `type` is `HOTP`.
- **Setup URI** (`uri`): `otp-provisioning-uri`.
- **Algorithm** (`algorithm`): `single-choice`. Choices: `SHA1`, `SHA256`, `SHA512`.
- **Digits** (`digits`): `integer`.
- **Period (seconds)** (`period`): `integer`. Shown when `type` is `TOTP`.
- **Counter** (`counter`): `integer`. Shown when `type` is `HOTP`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Security key

Inventory a physical security key, its PIN, and the accounts where it is registered.

Schema ID: `security-key`. Icon: `usb`. Title pattern: `{manufacturer} {model}`.

- **Manufacturer** (`manufacturer`): `short-text`.
- **Model** (`model`): `short-text`.
- **Device identifier** (`device-id`): `identifier`.
- **Registration records** (`registrations`): `hardware-security-key`. Repeatable.
- **PIN** (`pin`): `pin`.
- **Registered with** (`registered-with`): `record-reference`. Multiple links: `login`, `sso-account`, `cloud-account`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Recovery credentials

Keep backup codes and instructions together, optionally linked to the Login they recover.

Schema ID: `recovery-credentials`. Icon: `life-buoy`. Title pattern: `{account}`.

- **Account** (`account`): `short-text`.
- **Account record** (`account-record`): `record-reference`. Link: `login`.
- **Recovery codes** (`recovery-codes`): `recovery-code-set`.
- **Recovery instructions** (`instructions`): `long-text`.
- **Notes** (`notes`): `markdown`. Added automatically.

### SSO account

Record an identity-provider account, tenant, and login URL separately from applications that use it.

Schema ID: `sso-account`. Icon: `users`. Title pattern: `{provider} ({account})`.

- **Provider** (`provider`): `sso-provider`.
- **Account** (`account`): `username`.
- **Tenant** (`tenant`): `short-text`.
- **Login URL** (`login-url`): `url`.
- **Identity** (`identity`): `record-reference`. Link: `identity`, `digital-identity`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Application password

Keep an app-specific credential and its scope separate from the parent account password.

Schema ID: `application-password`. Icon: `app-window`. Title pattern: `{application} ({account})`.

- **Application** (`application`): `short-text`.
- **Account** (`account`): `username`.
- **Credential** (`password`): `application-password`. Required.
- **Account record** (`account-record`): `record-reference`. Link: `login`, `email-account`.
- **Scope** (`scopes`): `tags`.
- **Expiration** (`expiration`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### API credential

Record an API endpoint, key or secret, and the scopes or expiry associated with it.

Schema ID: `api-credential`. Icon: `key`. Title pattern: `{service}`.

- **Service** (`service`): `short-text`. Required.
- **Endpoint** (`endpoint`): `url`.
- **API key** (`key`): `api-key`.
- **API secret** (`secret`): `api-secret`.
- **Scopes** (`scopes`): `tags`.
- **Expiration** (`expiration`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### OAuth application

Document an OAuth client registration, its redirect URIs, scopes, and token endpoint.

Schema ID: `oauth-application`. Icon: `blocks`. Title pattern: `{name}`.

- **Name** (`name`): `short-text`.
- **Client ID** (`client-id`): `oauth-client-id`.
- **Client secret** (`client-secret`): `oauth-client-secret`.
- **Redirect URIs** (`redirect-uris`): `uri`. Repeatable.
- **Scopes** (`scopes`): `tags`.
- **Token endpoint** (`token-endpoint`): `url`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Access token

Keep an issued bearer token with its issuer, audience, scopes, and lifetime.

Schema ID: `access-token`. Icon: `ticket`. Title pattern: `{issuer}`.

- **Token** (`token`): `bearer-token`. Required.
- **Issuer** (`issuer`): `short-text`.
- **Audience** (`audience`): `short-text`.
- **Scopes** (`scopes`): `tags`.
- **Issued** (`issued`): `date-and-time`.
- **Expiration** (`expiration`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Physical access

Store a door, gate, or other site access code with instructions and expiry.

Schema ID: `physical-access`. Icon: `door-open`. Title pattern: `{location}`.

- **Location** (`location`): `short-text`.
- **Access code** (`code`): `pin`.
- **Access instructions** (`instructions`): `long-text`.
- **Expiration** (`expiration`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Digital access pass

Keep the identifier and QR payload of a digital pass with its validity dates.

Schema ID: `digital-access-pass`. Icon: `qr-code`. Title pattern: `{issuer}`.

- **Issuer** (`issuer`): `short-text`.
- **Identifier** (`identifier`): `identifier`.
- **QR code** (`qr`): `qr-code`. Secret override.
- **Valid from** (`valid-from`): `date`.
- **Valid until** (`valid-until`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

## Infrastructure and software development

### Server

Inventory a host and link to its SSH and administrator credentials.

Schema ID: `server`. Icon: `server`. Title pattern: `{hostname} ({environment})`.

- **Hostname** (`hostname`): `hostname`. Required.
- **IPv4 addresses** (`ipv4`): `ipv4-address`. Repeatable.
- **IPv6 addresses** (`ipv6`): `ipv6-address`. Repeatable.
- **Operating system** (`os`): `short-text`.
- **Environment** (`environment`): `single-choice`. Choices: `Development`, `Staging`, `Production`.

**Section: Access**

- **SSH keys** (`ssh-keys`): `record-reference`. Multiple links: `ssh-key`.
- **SSH connections** (`ssh-connections`): `record-reference`. Multiple links: `ssh-connection`.
- **Administrator credentials** (`admin-credentials`): `record-reference`. Multiple links: `login`, `password`.

**Outside sections**

- **Notes** (`notes`): `markdown`. Added automatically.

### Database

Document a database endpoint, login, connection string, and TLS settings.

Schema ID: `database`. Icon: `database`. Title pattern: `{database} on {hostname}`.

- **Engine** (`engine`): `single-choice`. Choices: `PostgreSQL`, `MySQL`, `MariaDB`, `SQLite`, `SQL Server`, `Oracle`, `MongoDB`, `Redis`, `Other`.
- **Hostname** (`hostname`): `hostname`.
- **Port** (`port`): `port`.
- **Database** (`database`): `short-text`.
- **Username** (`username`): `username`.
- **Password** (`password`): `password`.
- **Shared credential** (`credential`): `record-reference`. Link: `login`, `password`.
- **Connection string** (`connection-string`): `connection-string`. Secret override.
- **TLS** (`tls`): `single-choice`. Choices: `Disabled`, `Preferred`, `Required`, `Verify CA`, `Verify full`.
- **CA certificate** (`ca-certificate`): `x509-certificate`. Shown when `tls` is `Verify CA`.
- **Server** (`server`): `record-reference`. Link: `server`.
- **Notes** (`notes`): `markdown`. Added automatically.

### SSH key

Store SSH key material and passphrase alongside the public key’s identifying information.

Schema ID: `ssh-key`. Icon: `key-square`. Title pattern: `{comment}`.

- **Comment** (`comment`): `short-text`.
- **Private key** (`private-key`): `ssh-private-key`.
- **Public key** (`public-key`): `ssh-public-key`.
- **Fingerprint** (`fingerprint`): `ssh-key-fingerprint`.
- **Algorithm** (`algorithm`): `single-choice`. Choices: `Ed25519`, `RSA`, `ECDSA`, `Ed25519-SK`, `ECDSA-SK`, `DSA`.
- **Passphrase** (`passphrase`): `passphrase`.
- **Notes** (`notes`): `markdown`. Added automatically.

### SSH connection

Describe how to reach a host and which SSH key or jump host to use.

Schema ID: `ssh-connection`. Icon: `terminal`. Title pattern: `{username}@{host}`.

- **Host** (`host`): `hostname`. Required.
- **Username** (`username`): `username`.
- **Port** (`port`): `port`.
- **Key** (`key`): `record-reference`. Link: `ssh-key`.
- **Jump host** (`jump-host`): `record-reference`. Link: `ssh-connection`, `server`.
- **Server** (`server`): `record-reference`. Link: `server`.
- **Notes** (`notes`): `markdown`. Added automatically.

### SSL/TLS certificate

Keep a certificate, private key, chain, domains, and installation references together.

Schema ID: `ssl-tls-certificate`. Icon: `shield`. Title pattern: `{domains}`.

- **Certificate** (`certificate`): `x509-certificate`.
- **Private key** (`private-key`): `pem`. Secret override.
- **Passphrase** (`passphrase`): `passphrase`.
- **Chain** (`chain`): `certificate-chain`.
- **Issuer** (`issuer`): `short-text`.
- **Domains** (`domains`): `domain`. Repeatable.
- **Expiration** (`expiration`): `expiration-date`.
- **Installed on** (`servers`): `record-reference`. Multiple links: `server`, `hosting-account`.
- **Notes** (`notes`): `markdown`. Added automatically.

### GPG/PGP key

Keep public and private OpenPGP material together with identity, fingerprint, and expiry.

Schema ID: `gpg-pgp-key`. Icon: `lock-keyhole`. Title pattern: `{identity}`.

- **Public key** (`public-key`): `pgp-public-key`.
- **Private key** (`private-key`): `pgp-private-key`.
- **Passphrase** (`passphrase`): `passphrase`.
- **Fingerprint** (`fingerprint`): `fingerprint`.
- **Identity** (`identity`): `short-text`.
- **Expiration** (`expiration`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Cloud account

Record a cloud tenant or account, console URL, and related credentials and resources.

Schema ID: `cloud-account`. Icon: `cloud`. Title pattern: `{provider} {account-id}`.

- **Provider** (`provider`): `single-choice`. Choices: `AWS`, `Azure`, `Google Cloud`, `DigitalOcean`, `Cloudflare`, `Oracle Cloud`, `Other`.
- **Account ID** (`account-id`): `identifier`.
- **Credentials** (`credentials`): `record-reference`. Multiple links: `login`, `api-credential`.
- **Console URL** (`console-url`): `url`.
- **Associated resources** (`resources`): `record-reference`. Multiple links: any record type.
- **Notes** (`notes`): `markdown`. Added automatically.

### IAM service account

Keep a service principal’s key material, configuration, and documented permissions together.

Schema ID: `iam-service-account`. Icon: `user-cog`. Title pattern: `{principal}`.

- **Principal** (`principal`): `cloud-resource-identifier`.
- **Key ID** (`key-id`): `api-key`.
- **Secret key** (`secret`): `api-secret`.
- **Key file** (`key-file`): `configuration-file`. Secret override.
- **Permissions** (`permissions`): `long-text`.
- **Scopes** (`scopes`): `tags`.
- **Expiration** (`expiration`): `expiration-date`.
- **Cloud account** (`cloud-account`): `record-reference`. Link: `cloud-account`.
- **Notes** (`notes`): `markdown`. Added automatically.

### VPN

Record a VPN profile, endpoint, credentials, and certificates.

Schema ID: `vpn`. Icon: `network`. Title pattern: `{provider}`.

- **Provider** (`provider`): `short-text`.
- **Endpoint** (`endpoint`): `network-endpoint`.
- **Profile** (`profile`): `vpn-configuration`.
- **Username** (`username`): `username`.
- **Secret** (`secret`): `password`.
- **Certificates** (`certificates`): `x509-certificate`. Repeatable.
- **Notes** (`notes`): `markdown`. Added automatically.

### Wireless network

Keep a wireless network’s SSID, authentication settings, and credential.

Schema ID: `wireless-network`. Icon: `wifi`. Title pattern: `{ssid}`.

- **SSID** (`ssid`): `wi-fi-ssid`. Required.
- **Security protocol** (`security`): `wi-fi-authentication`. Choices: `WPA3`, `WPA2`, `WPA2-Enterprise`, `WPA`, `WEP`, `Open`.
- **Username** (`username`): `username`. Shown when `security` is `WPA2-Enterprise`.
- **Password** (`password`): `wi-fi-credential`.
- **Router** (`router`): `record-reference`. Link: `router`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Router

Keep a router’s management details, addresses, firmware, and associated wireless networks.

Schema ID: `router`. Icon: `router`. Title pattern: `{name}`.

- **Name** (`name`): `short-text`.
- **Management URL** (`management-url`): `url`.
- **Username** (`username`): `username`.
- **Password** (`password`): `password`.
- **IP address** (`ip`): `ipv4-address`.
- **MAC address** (`mac`): `mac-address`.
- **Firmware** (`firmware`): `short-text`.
- **Networks** (`networks`): `record-reference`. Multiple links: `wireless-network`.
- **Notes** (`notes`): `markdown`. Added automatically.

### DNS configuration

Document a domain’s nameservers and DNS records and link to provider credentials.

Schema ID: `dns-configuration`. Icon: `globe`. Title pattern: `{domain}`.

- **Domain** (`domain`): `domain`. Required.
- **Provider** (`provider`): `short-text`.
- **Nameservers** (`nameservers`): `hostname`. Repeatable.
- **Records** (`records`): `dns-record`. Repeatable.
- **Credentials** (`credentials`): `record-reference`. Multiple links: `login`, `api-credential`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Domain registration

Track a registered domain’s registrar, account, renewal, and transfer code.

Schema ID: `domain-registration`. Icon: `at-sign`. Title pattern: `{domain}`.

- **Domain** (`domain`): `domain`. Required.
- **Registrar** (`registrar`): `short-text`.
- **Account** (`account`): `record-reference`. Link: `login`.
- **Renewal date** (`renewal`): `renewal-date`.
- **Transfer code** (`transfer-code`): `activation-code`. Secret override.
- **Notes** (`notes`): `markdown`. Added automatically.

### Hosting account

Keep a hosted project’s account, endpoints, and associated credentials together.

Schema ID: `hosting-account`. Icon: `hard-drive`. Title pattern: `{provider} {project}`.

- **Provider** (`provider`): `short-text`.
- **Project** (`project`): `short-text`.
- **Account** (`account`): `username`.
- **Credentials** (`credentials`): `record-reference`. Multiple links: `login`, `api-credential`, `ssh-key`.
- **Endpoints** (`endpoints`): `url`. Repeatable.
- **Notes** (`notes`): `markdown`. Added automatically.

### Git repository

Document an existing Git repository and link to its access credentials. This is not the Git sync setup or a repository creator.

Schema ID: `git-repository`. Icon: `git-branch`. Title pattern: `{repository}`.

- **Repository URL** (`repository`): `git-repository`. Required.
- **Account** (`account`): `record-reference`. Link: `login`.
- **Deploy keys** (`deploy-keys`): `record-reference`. Multiple links: `ssh-key`.
- **Access tokens** (`access-tokens`): `record-reference`. Multiple links: `access-token`, `api-credential`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Container registry

Record where container images are hosted, their namespace, and the credentials used there.

Schema ID: `container-registry`. Icon: `container`. Title pattern: `{registry}`.

- **Registry URL** (`registry`): `url`.
- **Account** (`account`): `username`.
- **Credential** (`password`): `password`.
- **Shared credential** (`credential`): `record-reference`. Link: `login`, `access-token`.
- **Namespace** (`namespace`): `short-text`.
- **Notes** (`notes`): `markdown`. Added automatically.

### CI/CD configuration

Document a build or deployment project and collect its credentials and environment secrets.

Schema ID: `ci-cd-configuration`. Icon: `workflow`. Title pattern: `{project} on {platform}`.

- **Platform** (`platform`): `short-text`.
- **Project** (`project`): `short-text`.
- **Credentials** (`credentials`): `record-reference`. Multiple links: `login`, `api-credential`, `access-token`, `ssh-key`.
- **Deployment secrets** (`secrets`): `environment-variable-set`. Secret override.
- **Notes** (`notes`): `markdown`. Added automatically.

### Environment configuration

Record environment variables and other settings, with links to separately stored secrets.

Schema ID: `environment-configuration`. Icon: `variable`. Title pattern: `{environment}`.

- **Environment** (`environment`): `short-text`.
- **Variables** (`variables`): `environment-variable-set`.
- **Key-value pairs** (`pairs`): `key-value-pairs`.
- **Secret references** (`secrets`): `record-reference`. Multiple links: `password`, `api-credential`, `access-token`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Software license

Keep software licensing details, including the key, seat count, and expiry.

Schema ID: `software-license`. Icon: `badge-check`. Title pattern: `{product} {version}`.

- **Product** (`product`): `short-text`. Required.
- **Version** (`version`): `short-text`.
- **License key** (`license-key`): `license-key`.
- **Seats** (`seats`): `integer`.
- **Purchaser** (`purchaser`): `short-text`.
- **Expiration** (`expiration`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Hardware license

Track a hardware product’s identifier and activation code.

Schema ID: `hardware-license`. Icon: `cpu`. Title pattern: `{device}`.

- **Device** (`device`): `short-text`.
- **Identifier** (`identifier`): `identifier`.
- **Activation key** (`activation-key`): `activation-code`.
- **Manufacturer** (`manufacturer`): `short-text`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Backup configuration

Record a backup destination, credentials, encryption key, and retention notes.

Schema ID: `backup-configuration`. Icon: `archive-restore`. Title pattern: `{destination}`.

- **Destination** (`destination`): `uri`.
- **Credentials** (`credentials`): `record-reference`. Multiple links: `login`, `api-credential`, `ssh-key`.
- **Encryption key** (`encryption-key`): `symmetric-encryption-key`.
- **Retention** (`retention`): `short-text`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Encryption key

Document a symmetric key and its intended use, status, and rotation information.

Schema ID: `encryption-key`. Icon: `key-round`. Title pattern: `{name}`.

- **Name** (`name`): `short-text`.
- **Algorithm** (`algorithm`): `short-text`.
- **Key** (`key`): `symmetric-encryption-key`.
- **Fingerprint** (`fingerprint`): `fingerprint`.
- **Usage** (`usage`): `short-text`.

**Section: Lifecycle**

- **Status** (`status`): `status`. Choices: `Active`, `Retired`, `Revoked`, `Compromised`.
- **Created** (`created`): `date`.
- **Rotation interval** (`rotation-interval`): `rotation-interval`.
- **Expiration** (`expiration`): `expiration-date`.

**Outside sections**

- **Notes** (`notes`): `markdown`. Added automatically.

### Webhook

Keep a webhook endpoint, signing secret, events, and authentication or headers.

Schema ID: `webhook`. Icon: `webhook`. Title pattern: `{endpoint}`.

- **Endpoint** (`endpoint`): `url`. Required.
- **Signing secret** (`signing-secret`): `api-secret`.
- **Event types** (`events`): `tags`.
- **Authentication** (`authentication`): `http-authentication`.
- **Headers** (`headers`): `http-headers`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Infrastructure asset

Inventory an infrastructure asset by model, serial number, and location, with links to related credentials.

Schema ID: `infrastructure-asset`. Icon: `box`. Title pattern: `{manufacturer} {model}`.

- **Manufacturer** (`manufacturer`): `short-text`.
- **Model** (`model`): `short-text`.
- **Serial number** (`serial-number`): `identifier`.
- **Location** (`location`): `short-text`.
- **Related credentials** (`credentials`): `record-reference`. Multiple links: `login`, `password`, `ssh-key`.
- **Notes** (`notes`): `markdown`. Added automatically.

## Financial and commercial

### Credit card

Keep a credit card’s holder, issuer, card details, and PIN.

Schema ID: `credit-card`. Icon: `credit-card`. Title pattern: `{issuer} {cardholder}`.

- **Cardholder** (`cardholder`): `cardholder-name`.
- **Number** (`number`): `credit-card-number`.
- **Expiration** (`expiration`): `card-expiration`.
- **Verification code** (`verification-code`): `card-verification-code`.
- **PIN** (`pin`): `pin`.
- **Issuer** (`issuer`): `card-issuer`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Debit card

Keep a debit card’s details and optionally link it to the associated bank account.

Schema ID: `debit-card`. Icon: `credit-card`. Title pattern: `{cardholder}`.

- **Cardholder** (`cardholder`): `cardholder-name`.
- **Number** (`number`): `debit-card-number`.
- **Expiration** (`expiration`): `card-expiration`.
- **Verification code** (`verification-code`): `card-verification-code`.
- **PIN** (`pin`): `pin`.
- **Account** (`account`): `record-reference`. Link: `bank-account`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Bank account

Keep bank account and routing identifiers and optionally link to the online login.

Schema ID: `bank-account`. Icon: `landmark`. Title pattern: `{institution} {account-type}`.

- **Institution** (`institution`): `financial-institution`.
- **Account type** (`account-type`): `single-choice`. Choices: `Checking`, `Savings`, `Business`, `Money market`, `Other`.
- **Account number** (`account-number`): `bank-account-number`.
- **Routing number** (`routing-number`): `routing-number`.
- **Sort code** (`sort-code`): `sort-code`.
- **IBAN** (`iban`): `iban`.
- **SWIFT/BIC** (`swift`): `swift-bic`.
- **Online banking** (`login`): `record-reference`. Link: `login`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Investment account

Record an investment account, its beneficiaries, and its online login.

Schema ID: `investment-account`. Icon: `trending-up`. Title pattern: `{institution}`.

- **Institution** (`institution`): `financial-institution`.
- **Account number** (`account-number`): `bank-account-number`.
- **Beneficiaries** (`beneficiaries`): `record-reference`. Multiple links: `contact`, `identity`.
- **Login** (`login`): `record-reference`. Link: `login`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Retirement account

Record a retirement account and its beneficiaries.

Schema ID: `retirement-account`. Icon: `piggy-bank`. Title pattern: `{provider}`.

- **Provider** (`provider`): `financial-institution`.
- **Account identifier** (`account-id`): `bank-account-number`.
- **Beneficiaries** (`beneficiaries`): `record-reference`. Multiple links: `contact`, `identity`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Cryptocurrency wallet

Keep wallet addresses, key material, recovery phrase, and derivation paths together.

Schema ID: `cryptocurrency-wallet`. Icon: `bitcoin`. Title pattern: `{network}`.

- **Network** (`network`): `short-text`.
- **Addresses** (`addresses`): `wallet-address`. Repeatable.
- **Private keys** (`private-keys`): `cryptocurrency-private-key`. Repeatable.
- **Recovery phrase** (`recovery-phrase`): `mnemonic-recovery-phrase`.
- **Derivation paths** (`derivation-paths`): `derivation-path`. Repeatable.
- **Extended public key** (`extended-public-key`): `extended-public-key`.
- **Extended private key** (`extended-private-key`): `extended-private-key`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Cryptocurrency exchange

Track an exchange account, its login, and its API credentials.

Schema ID: `cryptocurrency-exchange`. Icon: `arrow-left-right`. Title pattern: `{exchange}`.

- **Exchange** (`exchange`): `short-text`.
- **Account** (`account`): `username`.
- **Password** (`password`): `password`.
- **Login** (`login`): `record-reference`. Link: `login`.
- **API credentials** (`api-credentials`): `record-reference`. Multiple links: `api-credential`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Insurance policy

Keep policy identification, coverage, premium, renewal, and documents.

Schema ID: `insurance-policy`. Icon: `umbrella`. Title pattern: `{provider} {policy-number}`.

- **Provider** (`provider`): `short-text`.
- **Policy number** (`policy-number`): `identifier`.
- **Coverage** (`coverage`): `long-text`.
- **Premium** (`premium`): `recurring-cost`.
- **Start date** (`start`): `date`.
- **Renewal date** (`renewal`): `renewal-date`.
- **Documents** (`documents`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Tax record

Organize tax files for a jurisdiction and year with an associated tax identifier.

Schema ID: `tax-record`. Icon: `file-text`. Title pattern: `{jurisdiction} {year}`.

- **Jurisdiction** (`jurisdiction`): `short-text`.
- **Year** (`year`): `year`.
- **Identifier** (`identifier`): `tax-identifier`.
- **Documents** (`documents`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Invoice

Record an invoice’s vendor, amount, due date, reference, and attachments.

Schema ID: `invoice`. Icon: `receipt-text`. Title pattern: `{vendor} {reference}`.

- **Vendor** (`vendor`): `short-text`.
- **Vendor record** (`vendor-record`): `record-reference`. Link: `vendor`, `organization`.
- **Amount** (`amount`): `currency-amount`.
- **Date** (`date`): `date`.
- **Due date** (`due-date`): `date`.
- **Reference** (`reference`): `identifier`.
- **Attachments** (`attachments`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Receipt

Record proof of purchase and link to any related warranty.

Schema ID: `receipt`. Icon: `receipt`. Title pattern: `{merchant} {purchase-date}`.

- **Merchant** (`merchant`): `short-text`.
- **Purchase date** (`purchase-date`): `date`.
- **Amount** (`amount`): `currency-amount`.
- **Warranty** (`warranty`): `record-reference`. Link: `warranty`.
- **Attachments** (`attachments`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Subscription

Track a recurring service’s cost, billing interval, renewal, and login.

Schema ID: `subscription`. Icon: `repeat`. Title pattern: `{provider}`.

- **Provider** (`provider`): `short-text`. Required.
- **Cost** (`cost`): `currency-amount`.
- **Billing interval** (`interval`): `single-choice`. Choices: `Weekly`, `Monthly`, `Quarterly`, `Yearly`.
- **Renewal date** (`renewal`): `renewal-date`.
- **Account** (`account`): `record-reference`. Link: `login`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Gift card

Keep a gift card’s number, PIN, balance as recorded, and expiry.

Schema ID: `gift-card`. Icon: `gift`. Title pattern: `{merchant}`.

- **Merchant** (`merchant`): `short-text`.
- **Card number** (`number`): `identifier`. Secret override.
- **PIN** (`pin`): `pin`.
- **Balance** (`balance`): `currency-amount`.
- **Expiry** (`expiry`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Reward program

Track loyalty membership, points as recorded, PIN, and associated login.

Schema ID: `reward-program`. Icon: `award`. Title pattern: `{program}`.

- **Program** (`program`): `short-text`.
- **Membership number** (`membership-number`): `membership-number`.
- **PIN** (`pin`): `pin`.
- **Points** (`points`): `integer`.
- **Login** (`login`): `record-reference`. Link: `login`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Financial agreement

Keep agreement parties, dates, amount, and a copy of the document.

Schema ID: `financial-agreement`. Icon: `handshake`. Title pattern: `{reference}`.

- **Parties** (`parties`): `short-text`. Repeatable.
- **Reference** (`reference`): `identifier`.
- **Start date** (`start`): `date`.
- **End date** (`end`): `expiration-date`.
- **Amount** (`amount`): `currency-amount`.
- **Document** (`document`): `document`.
- **Notes** (`notes`): `markdown`. Added automatically.

## Identity and personal documents

### Identity

Organize someone’s name, contact information, and basic personal details.

Schema ID: `identity`. Icon: `user`. Title pattern: `{given-name} {family-name}`.


**Section: Name**

- **Prefix** (`prefix`): `name-prefix`.
- **Given name** (`given-name`): `given-name`.
- **Middle name** (`middle-name`): `middle-name`.
- **Family name** (`family-name`): `family-name`.
- **Suffix** (`suffix`): `name-suffix`.
- **Preferred name** (`preferred-name`): `preferred-name`.

**Section: Contact**

- **Telephone numbers** (`telephones`): `telephone-number`. Repeatable.
- **Email addresses** (`emails`): `email-address`. Repeatable.
- **Addresses** (`addresses`): `address`. Repeatable.

**Section: Details**

- **Birth date** (`birth-date`): `birth-date`.
- **Nationality** (`nationality`): `nationality`.

**Outside sections**

- **Notes** (`notes`): `markdown`. Added automatically.

### Contact

Keep a person’s contact details, relationship, and organizational affiliation.

Schema ID: `contact`. Icon: `contact`. Title pattern: `{name}`.

- **Name** (`name`): `full-name`. Required.
- **Organization** (`organization`): `record-reference`. Link: `organization`.
- **Email addresses** (`emails`): `email-address`. Repeatable.
- **Telephone numbers** (`telephones`): `telephone-number`. Repeatable.
- **Addresses** (`addresses`): `address`. Repeatable.
- **Relationship** (`relationship`): `short-text`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Passport

Record passport details and optionally attach an existing image of the document.

Schema ID: `passport`. Icon: `book-user`. Title pattern: `{name} passport`.

- **Name** (`name`): `full-name`.
- **Number** (`number`): `passport-number`.
- **Nationality** (`nationality`): `nationality`.
- **Issuer** (`issuer`): `short-text`.
- **Birth date** (`birth-date`): `birth-date`.
- **Issued** (`issued`): `date`.
- **Expiration** (`expiration`): `expiration-date`.
- **Document image** (`image`): `document-scan`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Driver license

Record a driver license’s identifier, class, jurisdiction, and validity.

Schema ID: `driver-license`. Icon: `car`. Title pattern: `{name} driver license`.

- **Name** (`name`): `full-name`.
- **Identifier** (`number`): `driver-license-number`.
- **Jurisdiction** (`jurisdiction`): `state-or-province`.
- **Country** (`country`): `country`.
- **Class** (`class`): `short-text`.
- **Issued** (`issued`): `date`.
- **Expiration** (`expiration`): `expiration-date`.
- **Document image** (`image`): `document-scan`.
- **Notes** (`notes`): `markdown`. Added automatically.

### National identity card

Keep a national ID’s identifier, issuing authority, dates, and document image.

Schema ID: `national-identity-card`. Icon: `id-card`. Title pattern: `{name}`.

- **Name** (`name`): `full-name`.
- **Identifier** (`number`): `government-identifier`.
- **Issuing authority** (`authority`): `short-text`.
- **Issued** (`issued`): `date`.
- **Expiration** (`expiration`): `expiration-date`.
- **Document image** (`image`): `document-scan`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Social Security record

Keep a Social Security number and supporting document.

Schema ID: `social-security-record`. Icon: `hash`. Title pattern: `{name}`.

- **Name** (`name`): `full-name`.
- **Identifier** (`number`): `social-security-number`.
- **Document** (`document`): `document-scan`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Tax identifier

Store a person’s tax identifier separately from annual tax files.

Schema ID: `tax-identifier`. Icon: `percent`. Title pattern: `{name} ({jurisdiction})`.

- **Name** (`name`): `full-name`.
- **Identifier** (`number`): `tax-identifier`.
- **Jurisdiction** (`jurisdiction`): `short-text`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Birth certificate

Track a birth registration and keep a copy of the certificate.

Schema ID: `birth-certificate`. Icon: `baby`. Title pattern: `{name}`.

- **Name** (`name`): `full-name`.
- **Birth date** (`birth-date`): `birth-date`.
- **Registration number** (`registration-number`): `government-identifier`.
- **Authority** (`authority`): `short-text`.
- **Document** (`document`): `document-scan`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Marriage certificate

Record the parties, marriage date, jurisdiction, and certificate.

Schema ID: `marriage-certificate`. Icon: `heart`. Title pattern: `{parties}`.

- **Parties** (`parties`): `full-name`. Repeatable.
- **Date** (`date`): `date`.
- **Jurisdiction** (`jurisdiction`): `short-text`.
- **Document** (`document`): `document-scan`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Immigration document

Organize immigration documents by type, identifier, country, and dates.

Schema ID: `immigration-document`. Icon: `stamp`. Title pattern: `{document-type} {country}`.

- **Document type** (`document-type`): `short-text`.
- **Identifier** (`identifier`): `government-identifier`.
- **Country** (`country`): `country`.
- **Issued** (`issued`): `date`.
- **Expiration** (`expiration`): `expiration-date`.
- **Attachments** (`attachments`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Visa

Keep visa details, validity, and conditions, with a link to the passport.

Schema ID: `visa`. Icon: `plane`. Title pattern: `{country} {visa-type}`.

- **Country** (`country`): `country`.
- **Visa type** (`visa-type`): `short-text`.
- **Identifier** (`number`): `government-identifier`.
- **Valid from** (`valid-from`): `date`.
- **Valid until** (`valid-until`): `expiration-date`.
- **Conditions** (`conditions`): `long-text`.
- **Passport** (`passport`): `record-reference`. Link: `passport`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Membership

Track a membership ID, PIN, member name, and expiry.

Schema ID: `membership`. Icon: `users`. Title pattern: `{organization}`.

- **Organization** (`organization`): `short-text`.
- **Member name** (`name`): `full-name`.
- **Member ID** (`member-id`): `membership-number`.
- **PIN** (`pin`): `pin`.
- **Expiration** (`expiration`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Professional license

Track a professional credential’s issuing authority, number, and expiry.

Schema ID: `professional-license`. Icon: `briefcase-business`. Title pattern: `{profession}`.

- **Profession** (`profession`): `short-text`.
- **Issuing authority** (`authority`): `short-text`.
- **License number** (`number`): `government-identifier`.
- **Expiration** (`expiration`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Outdoor license

Record the restrictions, quotas, and validity of an outdoor activity license.

Schema ID: `outdoor-license`. Icon: `trees`. Title pattern: `{jurisdiction} {activity}`.

- **Jurisdiction** (`jurisdiction`): `short-text`.
- **Activity** (`activity`): `short-text`.
- **License number** (`number`): `government-identifier`.
- **Restrictions** (`restrictions`): `long-text`.
- **Quotas** (`quotas`): `key-value-pairs`.
- **Valid from** (`valid-from`): `date`.
- **Valid until** (`valid-until`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Educational record

Record a qualification, attendance dates, and related documents.

Schema ID: `educational-record`. Icon: `graduation-cap`. Title pattern: `{qualification}, {institution}`.

- **Institution** (`institution`): `short-text`.
- **Qualification** (`qualification`): `short-text`.
- **Start date** (`start`): `date`.
- **End date** (`end`): `date`.
- **Documents** (`documents`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Employment record

Keep employment dates, an employee number, related contacts, and documents.

Schema ID: `employment-record`. Icon: `briefcase`. Title pattern: `{employer}`.

- **Employer** (`employer`): `short-text`.
- **Employee number** (`employee-number`): `employee-number`.
- **Contacts** (`contacts`): `record-reference`. Multiple links: `contact`.
- **Start date** (`start`): `date`.
- **End date** (`end`): `date`.
- **Documents** (`documents`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Emergency contact

Identify who to contact in an emergency and keep their contact channels handy.

Schema ID: `emergency-contact`. Icon: `siren`. Title pattern: `{relationship}: {identity}`.

- **Identity** (`identity`): `record-reference`. Link: `identity`, `contact`.
- **Relationship** (`relationship`): `short-text`.
- **Telephone numbers** (`telephones`): `telephone-number`. Repeatable.
- **Email addresses** (`emails`): `email-address`. Repeatable.
- **Notes** (`notes`): `markdown`. Added automatically.

### Digital identity

Record a digital identity account and supporting verification documents.

Schema ID: `digital-identity`. Icon: `scan-face`. Title pattern: `{provider}`.

- **Provider** (`provider`): `short-text`.
- **Identifier** (`identifier`): `identifier`.
- **Verification documents** (`documents`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

## Medical and household

### Medical record

File a dated medical record by provider and reason with supporting attachments.

Schema ID: `medical-record`. Icon: `stethoscope`. Title pattern: `{reason} {date}`.

- **Provider** (`provider`): `short-text`.
- **Date** (`date`): `date`.
- **Reason** (`reason`): `short-text`.
- **Attachments** (`attachments`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Health insurance

Keep health plan identifiers and support telephone numbers.

Schema ID: `health-insurance`. Icon: `heart-pulse`. Title pattern: `{provider}`.

- **Provider** (`provider`): `short-text`.
- **Policy** (`policy-number`): `identifier`.
- **Member ID** (`member-id`): `membership-number`.
- **Group number** (`group-number`): `identifier`.
- **Contacts** (`contacts`): `telephone-number`. Repeatable.
- **Notes** (`notes`): `markdown`. Added automatically.

### Prescription

Record the medication and dosage as prescribed, provider, pharmacy, and refill dates.

Schema ID: `prescription`. Icon: `pill`. Title pattern: `{medication}`.

- **Medication** (`medication`): `short-text`. Required.
- **Dosage** (`dosage`): `short-text`.
- **Provider** (`provider`): `short-text`.
- **Pharmacy** (`pharmacy`): `short-text`.
- **Prescribed** (`prescribed`): `date`.
- **Refill date** (`refill`): `renewal-date`.
- **Expiration** (`expiration`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Vaccination record

Keep the vaccination date, provider, and certificate.

Schema ID: `vaccination-record`. Icon: `syringe`. Title pattern: `{vaccine} {date}`.

- **Vaccine** (`vaccine`): `short-text`. Required.
- **Date** (`date`): `date`.
- **Provider** (`provider`): `short-text`.
- **Certificate** (`certificate`): `document`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Medical device

Track the model, serial number, and documentation of a medical device.

Schema ID: `medical-device`. Icon: `activity`. Title pattern: `{manufacturer} {model}`.

- **Manufacturer** (`manufacturer`): `short-text`.
- **Model** (`model`): `short-text`.
- **Serial number** (`serial-number`): `identifier`.
- **Documentation** (`documentation`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Pet record

Keep pet identification, veterinary contact, and medical record links together.

Schema ID: `pet-record`. Icon: `paw-print`. Title pattern: `{name}`.

- **Name** (`name`): `short-text`. Required.
- **Species** (`species`): `short-text`.
- **Microchip ID** (`microchip-id`): `identifier`.
- **Veterinarian** (`veterinarian`): `record-reference`. Link: `contact`, `organization`.
- **Medical records** (`medical-records`): `record-reference`. Multiple links: `medical-record`, `vaccination-record`.
- **Photograph** (`photo`): `photograph`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Property

Organize ownership paperwork, property contacts, and access records.

Schema ID: `property`. Icon: `house`. Title pattern: `{address}`.

- **Address** (`address`): `address`.
- **Ownership records** (`ownership`): `multiple-files`.
- **Contacts** (`contacts`): `record-reference`. Multiple links: `contact`, `organization`.
- **Access records** (`access`): `record-reference`. Multiple links: `physical-access`, `safe-or-lock`, `home-security`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Vehicle

Keep vehicle identification, registration, documents, and insurance reference.

Schema ID: `vehicle`. Icon: `car-front`. Title pattern: `{manufacturer} {model}`.

- **Manufacturer** (`manufacturer`): `short-text`.
- **Model** (`model`): `short-text`.
- **VIN** (`vin`): `identifier`.
- **Registration** (`registration`): `identifier`.
- **Insurance** (`insurance`): `record-reference`. Link: `insurance-policy`.
- **Documents** (`documents`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Appliance

Record an appliance’s serial number, purchase date, and warranty.

Schema ID: `appliance`. Icon: `washing-machine`. Title pattern: `{manufacturer} {model}`.

- **Manufacturer** (`manufacturer`): `short-text`.
- **Model** (`model`): `short-text`.
- **Serial number** (`serial-number`): `identifier`.
- **Purchase date** (`purchase-date`): `date`.
- **Warranty** (`warranty`): `record-reference`. Link: `warranty`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Warranty

Track warranty scope, provider, expiry, and supporting paperwork.

Schema ID: `warranty`. Icon: `shield-check`. Title pattern: `{product}`.

- **Product** (`product`): `short-text`.
- **Provider** (`provider`): `short-text`.
- **Coverage** (`coverage`): `long-text`.
- **Purchase date** (`purchase-date`): `date`.
- **Expiration** (`expiration`): `expiration-date`.
- **Documents** (`documents`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Home security

Document a home security system’s access details and emergency contacts.

Schema ID: `home-security`. Icon: `alarm-smoke`. Title pattern: `{system}`.

- **System** (`system`): `short-text`.
- **Management URL** (`management-url`): `url`.
- **Username** (`username`): `username`.
- **Password** (`password`): `password`.
- **Codes** (`codes`): `pin`. Repeatable.
- **Emergency contacts** (`emergency-contacts`): `record-reference`. Multiple links: `emergency-contact`, `contact`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Utility account

Record a utility account number, service address, and login link.

Schema ID: `utility-account`. Icon: `plug`. Title pattern: `{provider}`.

- **Provider** (`provider`): `short-text`.
- **Account number** (`account-number`): `identifier`.
- **Service address** (`service-address`): `address`.
- **Login** (`login`): `record-reference`. Link: `login`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Travel reservation

Keep booking details, travel dates, travelers, and documents together.

Schema ID: `travel-reservation`. Icon: `luggage`. Title pattern: `{provider} {booking-reference}`.

- **Provider** (`provider`): `short-text`.
- **Booking reference** (`booking-reference`): `identifier`.
- **Dates** (`dates`): `date-range`.
- **Travelers** (`travelers`): `record-reference`. Multiple links: `identity`, `contact`.
- **Documents** (`documents`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Safe or lock

Keep a safe or lock combination and instructions grouped by location.

Schema ID: `safe-or-lock`. Icon: `vault`. Title pattern: `{location}`.

- **Location** (`location`): `short-text`.
- **Combination** (`combination`): `pin`.
- **Instructions** (`instructions`): `long-text`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Estate planning

Organize estate documents, related parties, contacts, and instructions.

Schema ID: `estate-planning`. Icon: `scroll`. Title pattern: `{document-name}`.

- **Document name** (`document-name`): `short-text`.
- **Document** (`document`): `document`.
- **Parties** (`parties`): `record-reference`. Multiple links: `identity`, `contact`, `organization`.
- **Relevant contacts** (`contacts`): `record-reference`. Multiple links: `contact`.
- **Instructions** (`instructions`): `long-text`.
- **Notes** (`notes`): `markdown`. Added automatically.

## General-purpose information

### Secure note

Keep free-form Markdown content with a title and optional attachments.

Schema ID: `secure-note`. Icon: `sticky-note`. Title pattern: `{title}`.

- **Title** (`title`): `short-text`.
- **Content** (`content`): `markdown`.
- **Attachments** (`attachments`): `multiple-files`.
No separate Notes field is added.

### Document

File one attachment with a title, description, and relevant dates.

Schema ID: `document`. Icon: `file`. Title pattern: `{title}`.

- **Title** (`title`): `short-text`.
- **File** (`file`): `file`.
- **Description** (`description`): `long-text`.
- **Created** (`created`): `date`.
- **Expiration** (`expiration`): `expiration-date`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Organization

Keep an organization’s website, contacts, and related vault records together.

Schema ID: `organization`. Icon: `building-2`. Title pattern: `{name}`.

- **Name** (`name`): `short-text`. Required.
- **Website** (`website`): `url`.
- **Contacts** (`contacts`): `record-reference`. Multiple links: `contact`.
- **Related records** (`related`): `record-reference`. Multiple links: any record type.
- **Notes** (`notes`): `markdown`. Added automatically.

### Project

Track a project’s dates and status and link to the infrastructure it uses.

Schema ID: `project`. Icon: `folder-kanban`. Title pattern: `{name}`.

- **Name** (`name`): `short-text`. Required.
- **Status** (`status`): `status`. Choices: `Planned`, `Active`, `On hold`, `Completed`, `Cancelled`.
- **Start date** (`start`): `date`.
- **End date** (`end`): `date`.
- **Infrastructure** (`infrastructure`): `record-reference`. Multiple links: `server`, `database`, `cloud-account`, `hosting-account`, `git-repository`, `infrastructure-asset`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Asset

Inventory one asset with its category, serial number, location, and recorded value.

Schema ID: `asset`. Icon: `package`. Title pattern: `{name}`.

- **Name** (`name`): `short-text`. Required.
- **Category** (`category`): `category`.
- **Serial number** (`serial-number`): `identifier`.
- **Value** (`value`): `currency-amount`.
- **Location** (`location`): `short-text`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Inventory

Track stock for an item with quantity, price, location, and supplier.

Schema ID: `inventory`. Icon: `boxes`. Title pattern: `{item}`.

- **Item** (`item`): `short-text`. Required.
- **Quantity** (`quantity`): `integer`.
- **Location** (`location`): `short-text`.
- **Purchase date** (`purchase-date`): `date`.
- **Price** (`price`): `currency-amount`.
- **Supplier** (`supplier`): `record-reference`. Link: `vendor`, `organization`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Bookmark

Save a URL with an optional title, description, and field-level tags.

Schema ID: `bookmark`. Icon: `bookmark`. Title pattern: `{title}`.

- **URL** (`url`): `url`. Required.
- **Title** (`title`): `short-text`.
- **Description** (`description`): `long-text`.
- **Tags** (`tags`): `tags`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Checklist

Keep a list of tasks that can be marked done.

Schema ID: `checklist`. Icon: `list-checks`. Title pattern: `{title}`.

- **Title** (`title`): `short-text`.
- **Tasks** (`tasks`): `checklist`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Journal entry

Keep a dated Markdown entry with optional attachments.

Schema ID: `journal-entry`. Icon: `notebook-pen`. Title pattern: `{date}`.

- **Date** (`date`): `date`.
- **Content** (`content`): `markdown`.
- **Attachments** (`attachments`): `multiple-files`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Knowledge entry

Store a reference note, keywords, and links to related records.

Schema ID: `knowledge-entry`. Icon: `library`. Title pattern: `{title}`.

- **Title** (`title`): `short-text`.
- **Content** (`content`): `rich-text`.
- **References** (`references`): `record-reference`. Multiple links: any record type.
- **Tags** (`tags`): `tags`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Configuration

Keep named settings and configuration files together.

Schema ID: `configuration`. Icon: `sliders-horizontal`. Title pattern: `{name}`.

- **Name** (`name`): `short-text`. Required.
- **Values** (`values`): `key-value-pairs`.
- **Files** (`files`): `configuration-file`. Repeatable.
- **Notes** (`notes`): `markdown`. Added automatically.

### Custom record

Start with no built-in fields and add fields specific to this record.

Schema ID: `custom`. Icon: `square-dashed`. Title pattern: none.

No predefined fields and no automatic Notes field.

## Compatibility

### Email account

Keep mailbox credentials, webmail and OTP details, and one or more sets of mail-server settings.

Schema ID: `email-account`. Icon: `mail`. Title pattern: `{address}`.

- **Email address** (`address`): `email-address`. Required.
- **Username** (`username`): `email-username`.
- **Password** (`password`): `password`.
- **Webmail URL** (`webmail`): `url`.
- **One-time password** (`totp`): `totp-secret`.

**Section: Mail servers**

- **Mail servers** (`servers`): `repeater`. Each entry has the child fields below.
  - **Protocol** (`protocol`): `single-choice`. Choices: `IMAP`, `POP3`, `SMTP`, `JMAP`, `Exchange`.
  - **Hostname** (`hostname`): `hostname`.
  - **Port** (`port`): `port`.
  - **TLS** (`tls`): `single-choice`. Choices: `None`, `STARTTLS`, `TLS`.
  - **Username** (`username`): `username`.
  - **Password** (`password`): `password`.
  - **Shared credential** (`credential`): `record-reference`. Link: `login`, `password`, `application-password`.

**Outside sections**

- **Notes** (`notes`): `markdown`. Added automatically.

### Instant messaging account

Record a messaging account, server, phone number, and sign-in details.

Schema ID: `instant-messaging-account`. Icon: `message-circle`. Title pattern: `{service} {username}`.

- **Service** (`service`): `short-text`.
- **Username** (`username`): `username`.
- **Password** (`password`): `password`.
- **Telephone number** (`telephone`): `telephone-number`.
- **Server** (`server`): `hostname`.
- **One-time password** (`totp`): `totp-secret`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Standalone address

Store an address and optional recipient independently of a contact or identity.

Schema ID: `standalone-address`. Icon: `map-pin`. Title pattern: `{address}`.

- **Recipient** (`recipient`): `full-name`.
- **Address** (`address`): `address`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Form-fill profile

Organize structured name, contact, address, and payment information for form filling where available.

Schema ID: `form-fill-profile`. Icon: `text-cursor-input`. Title pattern: `{profile-name}`.

- **Profile name** (`profile-name`): `short-text`.

**Section: Name**

- **Given name** (`given-name`): `given-name`.
- **Middle name** (`middle-name`): `middle-name`.
- **Family name** (`family-name`): `family-name`.

**Section: Contact**

- **Email address** (`email`): `email-address`.
- **Telephone number** (`telephone`): `telephone-number`.

**Section: Address**

- **Organization** (`organization`): `short-text`.
- **Street address** (`street`): `street-address`.
- **City** (`city`): `city`.
- **State or province** (`state`): `state-or-province`.
- **Postal code** (`postal-code`): `postal-code`.
- **Country** (`country`): `country`.

**Outside sections**

- **Birth date** (`birth-date`): `birth-date`.
- **Payment card** (`payment-card`): `record-reference`. Link: `credit-card`, `debit-card`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Telephone account

Keep telephone account details and account, SIM, and unlocking codes.

Schema ID: `telephone-account`. Icon: `phone`. Title pattern: `{provider} {telephone}`.

- **Provider** (`provider`): `short-text`.
- **Telephone number** (`telephone`): `telephone-number`.
- **Account number** (`account-number`): `identifier`.
- **Account PIN** (`account-pin`): `pin`.
- **SIM PIN** (`sim-pin`): `pin`.
- **PUK** (`puk`): `pin`.
- **Online account** (`login`): `record-reference`. Link: `login`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Remote desktop connection

Record the details and credentials for an RDP, VNC, or other remote desktop endpoint.

Schema ID: `remote-desktop-connection`. Icon: `monitor`. Title pattern: `{username}@{host}`.

- **Protocol** (`protocol`): `protocol`. Choices: `RDP`, `VNC`, `Other`.
- **Host** (`host`): `hostname`. Required.
- **Port** (`port`): `port`.
- **Windows domain** (`domain`): `short-text`. Shown when `protocol` is `RDP`.
- **Username** (`username`): `username`.
- **Password** (`password`): `password`.
- **Gateway** (`gateway`): `hostname`.
- **Server** (`server`): `record-reference`. Link: `server`.
- **Notes** (`notes`): `markdown`. Added automatically.

### Vendor

Keep supplier details, customer account number, and links to contacts and login.

Schema ID: `vendor`. Icon: `store`. Title pattern: `{name}`.

- **Name** (`name`): `short-text`. Required.
- **Website** (`website`): `url`.
- **Customer number** (`account-number`): `identifier`.
- **Email address** (`email`): `email-address`.
- **Telephone number** (`telephone`): `telephone-number`.
- **Address** (`address`): `address`.
- **Contacts** (`contacts`): `record-reference`. Multiple links: `contact`.
- **Login** (`login`): `record-reference`. Link: `login`.
- **Notes** (`notes`): `markdown`. Added automatically.
