# Data model

What `passcloud-core` implements of `requirements/data-architecture.md`. Encryption is in `cryptography.md`.

## Items

Everything in a vault is an item: one encrypted file, merged and synced on its own.

| `kind` | Holds |
|---|---|
| record (default) | `schema`, `fields`, fields of its own (`custom`), title, tags, aliases, folder, favorite, pinned, archived |
| `schema` | `definition`: a collection the user made |
| `folder` | A title and a parent folder |
| `view` | A saved query with layout, columns, sort and group. `group` is `tag`, `folder`, `type`, `none` or `field/<id>` (a board's columns); `sort` with `-` before it is back to front |
| `settings` | The user's choices |

`trashed` keeps an item recoverable. Deleting removes its contents and history for good.

A field is `{id, value}`. A value is `stored` (any JSON value), `derived` (a password recipe) or `reference` (links to records of the same vault, optionally to one of their fields). What the value means is in the field definition with the same ID, so renaming a field loses nothing.

## Field types, fields and schemas

A field's storage (`Storage`), meaning (field type), editor (`Interface`) and presentation (`Display`) are separate. The catalog is `src/field_types.rs`. A field definition can raise a type's sensitivity, never lower it. A type or a definition this version does not know is concealed secret text.

Built-in templates are declared in `src/templates.txt` in the same model users have. A custom schema cannot take a built-in ID. Definitions are exported and imported without records.

See the [record template catalog](record-types.md) and [field type catalog](field-types.md) for the built-in definitions, formats, and supported behavior.

Checks and conditions are data (`Rule`, `Condition`); there is no code in a schema. Computed fields use the language documented in `src/formula.rs`. A formula may not read a secret field, directly or through a link.

## Not enforced here

`unique` and link targets are checked when a record is validated; two devices can still create a duplicate. Sensitivity governs handling after decryption; it is not a separate key.
