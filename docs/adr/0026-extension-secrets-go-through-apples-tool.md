# Extension secrets go through Apple's `security` tool

Status: Accepted

## Decision

On macOS `crates/rupd/src/extensions/keychain.rs` keeps, reads and deletes each Extension secret by running `/usr/bin/security`, never in-process. The value goes in on the tool's standard input, so no process list shows it, as base64, so the tool prints every value back unchanged. The tool's input line holds 4,095 bytes, so a longer value is refused. An item an earlier build kept in-process is never read, because that read would ask: the secret shows as not set until the user saves it again. The names of kept headers sit in the item's comment, so listing them reads no value (XM22).

## Why

The login keychain checks two things on a read: the item's trusted applications, and its partition list, which names the creator. An app signed without a certificate is named by its code hash, and every update changes the hash, so macOS asked for the login password after each one. Measured with two differently built binaries on a keychain in `~/Library/Keychains`, where the partition list is checked:

| Way | Read by the other build |
| --- | --- |
| Item kept in-process | refused |
| Same signing identifier as its designated requirement | refused |
| Both builds in the trusted applications | refused |
| Any application trusted | refused |
| Item created by `security`, value replaced in-process | `security` is refused |
| Item created and read by `security` | read, no prompt |

The keychain access group needs a signing team, and changing a partition list needs the login password.

## Cost

An app that reads the item itself is still refused, but any program the user runs can run `security` and read it without a prompt. Only a signing certificate gives the Daemon an identity macOS can tell from theirs.
