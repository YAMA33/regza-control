# REGZA 通信プロトコル仕様

[English](protocol.md) | **日本語**

`regza_control` が REGZA テレビと通信する際のプロトコル、ペアリング時の暗号処理、HTTP Digest 認証、および利用する API エンドポイントの仕様をまとめたドキュメントです。

---

## 1. 通信の基本仕様

| 項目 | 仕様 |
| :--- | :--- |
| プロトコル | HTTPS（TLS） |
| デフォルトポート | TCP `4430`（`--port` または環境変数 `REGZA_PORT` で変更可能） |
| サーバー証明書 | テレビ固有の自己署名証明書のため、クライアント側で証明書検証を無効化して接続 |
| 認証方式 | HTTP Digest 認証（チャレンジ・レスポンス方式） |
| タイムアウト | 通常リクエスト 5 秒（ペアリング中断時のキャンセル要求は 3 秒） |
| ホスト指定 | IPv4 / IPv6（URL 構築時に自動で `[...]` を付与）/ ホスト名（mDNS `.local` 等） |

---

## 2. 通信シーケンス

### 2.1 ペアリングシーケンス

```mermaid
sequenceDiagram
    actor User as ユーザー
    participant CLI as regza_control
    participant TV as REGZA TV (:4430)

    CLI->>TV: POST /v2/public/request_connection (user_id)
    TV-->>CLI: 200 OK {status: 0, password: "<hex>", salt: "<ascii>"}
    TV->>User: テレビ画面に 4 桁 PIN を表示（有効期限 約60秒）
    User->>CLI: 4 桁 PIN を入力
    Note over CLI: PBKDF2-HMAC-SHA1 (1331回) で鍵導出<br/>AES-128-CBC (IV=0, PKCS#7) で password を復号
    CLI->>TV: POST /v2/remote/confirm_connection (認証なし・空ボディ)
    TV-->>CLI: 401 Unauthorized (WWW-Authenticate: Digest ...)
    CLI->>TV: POST /v2/remote/confirm_connection (Authorization: Digest ...)
    TV-->>CLI: 200 OK {status: 0}
    Note over CLI: host / port / user_id / 復号済み password を<br/>regza_creds.yaml に保存
```

### 2.2 リモコンキー送信・API 照会シーケンス

```mermaid
sequenceDiagram
    participant CLI as regza_control
    participant TV as REGZA TV (:4430)

    CLI->>TV: GET /remote/remote.htm?key=40BF12 (認証なし)
    TV-->>CLI: 401 Unauthorized (WWW-Authenticate: Digest ...)
    Note over CLI: WWW-Authenticate を解析し<br/>Digest 認証ヘッダを生成
    CLI->>TV: GET /remote/remote.htm?key=40BF12 (Authorization: Digest ...)
    TV-->>CLI: 200 OK (Body: "0")
```

---

## 3. ペアリングプロトコル詳細

### 3.1 ユーザー ID（`user_id`）

ペアリング時にクライアント識別子として **ハイフン区切りの MAC アドレス形式**（例: `AA-BB-CC-DD-EE-01`）を送信します。

`--user-id`（および環境変数 `REGZA_USER_ID`）を省略して空欄で進めた場合、`regza_control` はランダムな 6 バイトを生成し、先頭バイトを `(b & 0xFE) | 0x02`（ユニキャスト・ローカル管理アドレス）に設定した擬似 MAC アドレスを自動生成します。

### 3.2 Step 1: 接続要求（PIN 表示）

- **エンドポイント**: `POST https://<host>:<port>/v2/public/request_connection`
- **認証**: 不要
- **リクエスト形式**: `application/x-www-form-urlencoded`
  - `user_id=<USER_ID>`
- **レスポンス例（成功時）**:
  ```json
  {
    "status": 0,
    "password": "<16進文字列（AES-128-CBC 暗号文）>",
    "salt": "<ASCII 文字列（例: 8文字）>"
  }
  ```

#### リトライ・キャンセル挙動

- `status != 0` が返った場合、過去の未完了セッションが残っている可能性があるため `POST /v2/public/cancel_connection`（`user_id=<USER_ID>`）を送信してから `request_connection` を 1 回だけリトライします。
- PIN の有効期限は **約 60 秒** です。期限切れ後に接続確定を行うと `HTTP 401` になります。
- PIN 入力待ち中に空入力または `Ctrl+C` で中断した場合は、`POST /v2/public/cancel_connection` を送信してテレビ画面の PIN 表示をキャンセルします。

### 3.3 Step 2: パスワードの復号

`request_connection` で返された `password` は、テレビ画面に表示された 4 桁の PIN と `salt` から導出した鍵で暗号化されています。

1. **鍵導出（PBKDF2-HMAC-SHA1）**
   - パスワード入力: 4 桁の PIN（UTF-8 / ASCII バイト列）
   - ソルト: レスポンスの `salt`（UTF-8 / ASCII バイト列）
   - 反復回数: `1331`
   - 出力鍵長: `16` バイト（128 bit）
2. **復号（AES-128-CBC）**
   - 鍵: 上記で導出した 16 バイト鍵
   - IV: 16 バイトのオールゼロ（`0x00` × 16）
   - 暗号文: レスポンスの `password` を 16 進デコードしたバイト列（16 バイトの倍数）
   - パディング: PKCS#7（アンパディング後のバイト列を UTF-8 / ASCII 文字列として解釈）

復号に成功すると、以後の HTTP Digest 認証で使用するパスワード文字列（通常 32 文字の ASCII）が得られます。

### 3.4 Step 3: 接続確定

- **エンドポイント**: `POST https://<host>:<port>/v2/remote/confirm_connection`
- **認証**: HTTP Digest 認証（ユーザー名 = `user_id`、パスワード = 復号したパスワード）
- **リクエストボディ**: 空
- **レスポンス例（成功時）**:
  ```json
  {
    "status": 0
  }
  ```

### 3.5 認証情報の保存形式（`regza_creds.yaml`）

ペアリング成功後、複数台の認証情報はターゲット名ごとに以下の YAML 形式で 1 ファイルに保存されます。

```yaml
default: living
targets:
  living:
    host: 192.168.1.10
    port: 4430
    user_id: AA-BB-CC-DD-EE-01
    password: <復号済みのパスワード>
  bedroom:
    host: 192.168.1.11
    port: 4430
    user_id: AA-BB-CC-DD-EE-02
    password: <復号済みのパスワード>
```

---

## 4. HTTP Digest 認証の処理フロー

認証が必要なエンドポイントへのリクエストは、次の 2 段階で実行されます（`src/http_client.rs`）。

1. `Authorization` ヘッダなしで対象 URL へリクエスト（`GET` または空ボディ `POST`）を送信します。
2. サーバーから `HTTP 401 Unauthorized` と `WWW-Authenticate` ヘッダが返された場合、ヘッダ内のチャレンジパラメータ（`realm`、`nonce`、`qop` 等）を解析します。
3. リクエストメソッド、リクエスト URI（パスおよびクエリ文字列）、`user_id`、`password` を用いて Digest 認証レスポンスを計算します。
4. `Authorization: Digest ...` ヘッダを付与して同一リクエストを再送します。

---

## 5. API エンドポイント一覧

### 5.1 ペアリング関連

| メソッド | パス | 認証 | パラメータ / ボディ | 用途 |
| :--- | :--- | :--- | :--- | :--- |
| `POST` | `/v2/public/request_connection` | なし | Form: `user_id` | ペアリング開始・PIN 表示・暗号化パスワード取得 |
| `POST` | `/v2/public/cancel_connection` | なし | Form: `user_id` | 進行中のペアリング要求をキャンセル |
| `POST` | `/v2/remote/confirm_connection` | Digest | 空ボディ | 復号パスワードを用いてペアリングを確定 |

### 5.2 リモコンキー送信

| メソッド | パス | 認証 | パラメータ | 用途 |
| :--- | :--- | :--- | :--- | :--- |
| `GET` | `/remote/remote.htm?key=<HEX_CODE>` | Digest | クエリ `key`（大文字 16 進コード） | リモコンキーの送信 |

- `<HEX_CODE>` は 6 桁の 16 進 IR コードです（例: 電源トグル `40BF12`、入力切替 `40BF0F`、HDMI 1 `40BE37`）。
- レスポンスは `HTTP 200` で返り、本文に結果を示す数値文字列が含まれます。
  - 通常、`"0"` が正常受付、非ゼロ（例: `"5"`）は非対応コードやエラーを示します。
- キー名とコードの対応表は `regza_config.yaml` および [README.ja.md](../README.ja.md#リモコンコード一覧) を参照してください。

### 5.3 情報取得・汎用照会

| メソッド | パス | 認証 | 対応サブコマンド | 用途 |
| :--- | :--- | :--- | :--- | :--- |
| `GET` | `/v2/remote/support` | Digest | `regza_control support` | テレビがサポートする API エンドポイント一覧を JSON で取得 |
| `GET` | `/v2/remote/play/status` | Digest | `regza_control status` | 再生状態を取得（機種によって非対応の場合あり） |
| `GET` | `<任意のパス>` | Digest | `regza_control get <path>` | 任意のパスへ GET リクエストを送信（例: `/public/feature`, `/public/support`） |

#### `/v2/remote/support` のレスポンス例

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

## 6. 運用・セキュリティ上の注意点

- **自己署名証明書の扱い**: テレビ側の TLS 証明書は自己署名であるため、証明書検証を無効化しています。信頼できるローカル LAN 内での利用を前提としています。
- **認証情報ファイルの管理**: `regza_creds.yaml` には復号済みの平文パスワードが保存されます。Git リポジトリへのコミットや外部共有は行わないでください（`.gitignore` に登録済み）。
- **電源 OFF（待機）時の通信**: 電源 OFF 状態から `power` / `power_on` 等を送信する場合、テレビ側のネットワーク待機・外部連携設定が有効になっている必要があります。
- **機種依存の差異**: 対応している API エンドポイントやリモコンキーコードは REGZA の世代・機種によって異なります。
