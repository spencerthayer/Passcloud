# Integrations

## AI agents: `passcloud mcp`

`passcloud mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server on standard input and
output. An agent asks it to do things with secrets. No response holds a stored secret.

**A new vault grants nothing.** You allow each thing yourself:

```sh
# See names, sites, tags and field names. Never values.
passcloud mcp grant metadata Stripe GitHub     # or: --all

# Run one command, exactly as written, with secrets in its environment.
passcloud mcp grant run deploy --env STRIPE_KEY=passcloud://Stripe/key -- ./deploy.sh

# Get the current one-time code of a record. The setup secret is never given.
passcloud mcp grant totp GitHub

passcloud mcp grants                            # what agents may do
passcloud mcp revoke run deploy                 # also: metadata, totp, all
```

A record with any grant is also visible by name. Revoking takes effect at once, also while the server runs.

### Setting up a client

The server needs your master password, and an agent's host starts it without a terminal. Either set
`SSH_ASKPASS` to a program that asks you and prints what you typed, or send the password as the first line of
standard input:

```json
{
  "mcpServers": {
    "passcloud": { "command": "passcloud", "args": ["mcp"], "env": { "SSH_ASKPASS": "/path/to/askpass" } }
  }
}
```

A macOS askpass program:

```sh
#!/bin/sh
exec osascript -e 'on run argv' -e 'text returned of (display dialog (item 1 of argv) default answer "" with hidden answer)' -e 'end run' "$1"
```

With `--master-stdin`, a wrapper feeds the password before the protocol, for example from a password store
the agent cannot read: `(print-master-password; cat) | passcloud mcp --master-stdin`. A High Security vault
whose recovery secret is not kept on the device also needs `--recovery-secret-file`.

The server locks and stops after 15 minutes without a request (`--idle 1h`, `--idle never`).

### Tools

| Tool | What it does |
| --- | --- |
| `list_records` | Names of the records you let it see. A query matches name, site, tag, folder and template, never a value |
| `list_operations` | The granted commands and one-time codes |
| `run_operation` | Runs a granted command. The agent cannot change or add arguments |
| `totp_code` | The current code of a granted record |

Every use is written to standard error, without values. Counter-based (HOTP) codes are never given.

### What a granted command gets and returns

- The program's full path, the arguments, the folder, and `HOME`, `PATH` and a few other variables are
  recorded when you grant it. Nothing from the client's environment reaches the command.
- It reads nothing from standard input, and is stopped after 60 seconds (`--timeout`, at most 600).
- The agent gets the exit status. What the command prints is returned only with `--output`, with the secrets
  blanked, also in hex, Base64 and URL encoding. Output over 64 KiB, or output with a secret shorter than six
  characters, is withheld entirely.

### What this protects, and what it does not

- Grants are kept on this device, outside the vault folder, sealed with the vault key. A program that can
  write your files cannot add a grant without the master password. It can put back an older copy of the file,
  and with it a grant you revoked.
- Blanking cannot catch a command that changes a secret before printing it. Grant `--output` only for commands
  whose output you know.
- A command runs what it reads. If an agent can edit the script, `package.json`, `Makefile` or configuration a
  granted command uses, it can make that command send the secret anywhere. Grant commands that run only files
  the agent cannot change.
- An agent that runs as you, with a shell, can read what you can read. It gets nothing from the vault without
  the master password, so do not put that password where the agent can find it.
- A one-time code is given to the agent, which can use it until it expires.

## Action sequences

A record can hold the steps that enter it somewhere:

```sh
passcloud sequence set Mail type:username key:tab type:password key:enter delay:500
passcloud sequence show Mail
passcloud sequence remove Mail
```

There are three kinds of step: `type:FIELD`, `key:tab|enter|space` and `delay:MILLISECONDS` (1 to 10000), at
most 64 of them. A record or an imported template cannot run a command or reach the network this way. The
steps are kept in the record's `action-sequence` field, encrypted and synced with it.

**Passcloud does not type them for you.** On macOS, sending keystrokes to other programs needs the
Accessibility permission for the terminal, which lets every program started there control the whole computer.

## `pass` stores

An existing [`pass`](https://www.passwordstore.org), gopass or passage store can be read where it is:

```sh
passcloud pass list
passcloud pass get web/github.com                    # copies the password
passcloud pass get web/github.com --field otp        # the current code, as pass-otp keeps it
passcloud pass import                                # everything, or: passcloud pass import web
```

The store is `--store`, else `$PASSWORD_STORE_DIR`, else `~/.password-store`. Entries are decrypted by your
`gpg` (`.gpg`) or `age` (`.age`, with `--identity` or `~/.passage/identities`), only when asked for. Nothing is
written to the store. `list` and `get` need no vault and no master password.

**A `pass` store is weaker than a Passcloud vault.** Its entry names and folders are plain file names, so
anyone who sees the files learns where you have accounts; it has no schemas, and its protection is that of
your GnuPG or age key. `import` brings the entries into the vault.
