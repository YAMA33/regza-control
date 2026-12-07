# REGZA Communication Protocol Specification

**English** | [日本語](protocol.ja.md)

This document describes the network protocol, pairing cryptography, HTTP Digest authentication flow, and API endpoints used by `regza_control` to communicate with REGZA TVs.

---

## 1. Transport & General Specifications

| Item | Specification |
| :--- | :--- |
| Protocol | HTTPS (TLS) |
| Default Port | TCP `4430` (overridable via `--port` or `REGZA_PORT`) |
| Server Certificate | TV-specific self-signed certificate; certificate verification is disabled on the client |
| Authentication | HTTP Digest Authentication (challenge-response) |
| Timeout | 5 seconds for normal requests (3 seconds for cancel requests on Ctrl+C) |
| Host Addressing | IPv4 / IPv6 (automatically bracketed as `[...]` in URLs) / hostname (e.g., mDNS `.local`) |

---

## 2. Communication Sequences

### 2.1 Pairing Sequence

```mermaid
sequenceDiagram
    actor User
    participant CLI as regza_control
    participant TV as REGZA TV (:4430)

    CLI->>TV: POST /v2/public/request_connection (user_id)
    TV-->>CLI: 200 OK {status: 0, password: "<hex>", salt: "<ascii>"}
    TV->>User: Display 4-digit PIN on TV screen (~60s TTL)
    User->>CLI: Enter 4-digit PIN
    Note over CLI: Derive key via PBKDF2-HMAC-SHA1 (1331 iter)<br/>Decrypt password via AES-128-CBC (IV=0, PKCS#7)
    CLI->>TV: POST /v2/remote/confirm_connection (no auth, empty body)
    TV-->>CLI: 401 Unauthorized (WWW-Authenticate: Digest ...)
    CLI->>TV: POST /v2/remote/confirm_connection (Authorization: Digest ...)
    TV-->>CLI: 200 OK {status: 0}
    Note over CLI: Save host / port / user_id / decrypted password<br/>to regza_creds.yaml
```

### 2.2 Remote Key & API Query Sequence

```mermaid
sequenceDiagram
    participant CLI as regza_control
    participant TV as REGZA TV (:4430)

    CLI->>TV: GET /remote/remote.htm?key=40BF12 (no auth)
    TV-->>CLI: 401 Unauthorized (WWW-Authenticate: Digest ...)
    Note over CLI: Parse WWW-Authenticate and<br/>compute Digest authorization header
    CLI->>TV: GET /remote/remote.htm?key=40BF12 (Authorization: Digest ...)
    TV-->>CLI: 200 OK (Body: "0")
```

---

## 3. Pairing Protocol Details

### 3.1 User ID (`user_id`)

The client identifies itself using a **hyphen-separated MAC address format** (e.g., `AA-BB-CC-DD-EE-01`).

If `--user-id` (and the `REGZA_USER_ID` environment variable) is omitted and left blank at the prompt, `regza_control` generates a random 6-byte locally administered unicast pseudo-MAC address by setting the first byte to `(b & 0xFE) | 0x02`.

### 3.2 Step 1: Request Connection (Display PIN)

- **Endpoint**: `POST https://<host>:<port>/v2/public/request_connection`
- **Authentication**: None
- **Request Format**: `application/x-www-form-urlencoded`
  - `user_id=<USER_ID>`
- **Response Example (Success)**:
  ```json
  {
    "status": 0,
    "password": "<hex-encoded AES-128-CBC ciphertext>",
    "salt": "<ASCII string (e.g. 8 chars)>"
  }
  ```

#### Retry & Cancellation Behavior

- If `status != 0` is returned, a stale pairing session may remain on the TV. The client sends `POST /v2/public/cancel_connection` (`user_id=<USER_ID>`) and retries `request_connection` once.
- The PIN expires after **approximately 60 seconds**. Sending `confirm_connection` after expiration results in `HTTP 401`.
- If the user enters an empty PIN or interrupts with `Ctrl+C`, the client sends `POST /v2/public/cancel_connection` to dismiss the PIN prompt on the TV.

### 3.3 Step 2: Password Decryption

The `password` returned by `request_connection` is encrypted with a key derived from the 4-digit PIN displayed on the TV and the returned `salt`.

1. **Key Derivation (PBKDF2-HMAC-SHA1)**
   - Password input: 4-digit PIN (UTF-8 / ASCII bytes)
   - Salt: `salt` from response (UTF-8 / ASCII bytes)
   - Iterations: `1331`
   - Derived key length: `16` bytes (128-bit)
2. **Decryption (AES-128-CBC)**
   - Key: 16-byte derived key from above
   - IV: 16 bytes of all zeros (`0x00` × 16)
   - Ciphertext: hex-decoded bytes of `password` (multiple of 16 bytes)
   - Padding: PKCS#7 (the unpadded plaintext is decoded as UTF-8 / ASCII)

The decrypted plaintext (typically a 32-character ASCII string) is the password used for HTTP Digest authentication.

### 3.4 Step 3: Confirm Connection

- **Endpoint**: `POST https://<host>:<port>/v2/remote/confirm_connection`
- **Authentication**: HTTP Digest Authentication (`username = user_id`, `password = decrypted password`)
- **Request Body**: Empty
- **Response Example (Success)**:
  ```json
  {
    "status": 0
  }
  ```

### 3.5 Credentials File Format (`regza_creds.yaml`)

Upon successful pairing, credentials for one or more TVs are stored in a single YAML file keyed by target name:

```yaml
default: living
targets:
  living:
    host: 192.168.1.10
    port: 4430
    user_id: AA-BB-CC-DD-EE-01
    password: <decrypted password>
  bedroom:
    host: 192.168.1.11
    port: 4430
    user_id: AA-BB-CC-DD-EE-02
    password: <decrypted password>
```

---

## 4. HTTP Digest Authentication Flow

Requests to authenticated endpoints follow a two-step challenge-response flow (`src/http_client.rs`):

1. Send the initial request (`GET` or empty-body `POST`) without an `Authorization` header.
2. When the TV responds with `HTTP 401 Unauthorized` and a `WWW-Authenticate` header, parse the challenge parameters (`realm`, `nonce`, `qop`, etc.).
3. Compute the Digest authorization response using the HTTP method, request URI (path + query string), `user_id`, and `password`.
4. Resend the same request with the `Authorization: Digest ...` header attached.

---

## 5. API Endpoints

### 5.1 Pairing

| Method | Path | Auth | Parameters / Body | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `POST` | `/v2/public/request_connection` | None | Form: `user_id` | Initiate pairing, show PIN on TV, receive encrypted password & salt |
| `POST` | `/v2/public/cancel_connection` | None | Form: `user_id` | Cancel an in-progress pairing request |
| `POST` | `/v2/remote/confirm_connection` | Digest | Empty body | Confirm pairing using the decrypted password |

### 5.2 Remote Control Key Transmission

| Method | Path | Auth | Parameters | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `GET` | `/remote/remote.htm?key=<HEX_CODE>` | Digest | Query `key` (uppercase hex code) | Send a remote control key |

- `<HEX_CODE>` is a 6-digit hexadecimal IR code (e.g., `40BF12` for power toggle, `40BF0F` for input switch, `40BE37` for HDMI 1).
- The TV responds with `HTTP 200` and a numeric status string in the body:
  - `"0"` typically indicates success; non-zero values (e.g., `"5"`) indicate an unsupported code or error.
- See `regza_config.yaml` and [README.md](../README.md#remote-control-key-codes) for the full key code table.

### 5.3 Device Info & Generic Queries

| Method | Path | Auth | CLI Subcommand | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `GET` | `/v2/remote/support` | Digest | `regza_control support` | Retrieve supported API endpoints in JSON |
| `GET` | `/v2/remote/play/status` | Digest | `regza_control status` | Retrieve playback status (availability varies by model) |
| `GET` | `<arbitrary path>` | Digest | `regza_control get <path>` | Send a GET request to any path (e.g., `/public/feature`, `/public/support`) |

#### Example Response for `/v2/remote/support`

```json
{
  "status": 0,
  "command": [
    {
      "http_method": "POST",
      "resource": "/v2/public/cancel_connection",
      "params": ["access_code", "current_time", "user_id"]
    },
    {
      "http_method": "POST",
      "resource": "/v2/public/request_connection",
      "params": ["access_code", "current_time", "user_id"]
    },
    {
      "http_method": "POST",
      "resource": "/v2/remote/confirm_connection",
      "params": []
    },
    {
      "http_method": "GET",
      "resource": "/public/feature",
      "params": []
    },
    {
      "http_method": "GET",
      "resource": "/public/support",
      "params": ["http_method", "params", "resource"]
    },
    {
      "http_method": "GET",
      "resource": "/v2/remote/support",
      "params": []
    }
  ]
}
```

---

## 6. Security & Operational Notes

- **Self-signed TLS certificate**: Certificate validation is disabled because the TV uses a self-signed certificate. This tool is intended for use on a trusted local LAN.
- **Credential storage**: `regza_creds.yaml` stores the decrypted password in plaintext. Do not commit or share this file (it is excluded via `.gitignore`).
- **Standby behavior**: Sending commands such as `power` / `power_on` while the TV is powered off may require enabling network standby / external control settings on the TV.
- **Model differences**: Supported API endpoints and remote key codes vary across REGZA generations and models.
