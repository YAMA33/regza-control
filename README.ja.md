# regza_control

[English](README.md) | **日本語**

![regza-control - Smart TV Control](docs/images/top_image.jpeg)

REGZA テレビ（HTTPS / ポート 4430・HTTP Digest 認証）とペアリングし、リモコンキー送信や API 照会を行う Rust 製単一バイナリツールです。CLI 操作だけでなくバイナリ内蔵の Web GUI リモコンも備えており、REGZA を PC モニター替わりに使う際など、PC からリモートで REGZA を制御するのに最適です。

## 必要環境

- **ネットワーク**: 本ツールを安定して利用するため、REGZA テレビは**固定 IP アドレス**（ルーターの DHCP 予約など）を割り当てるか、**ホスト名の名称解決**（mDNS `.local` やローカル DNS など）が可能な状態で運用することを推奨します（ペアリング時に指定したホストが `regza_creds.yaml` に保存されるため）。
- **ソースからビルドする場合のみ必要**:
  - **Rust**（`cargo` / `rustc`）: [rustup.rs](https://rustup.rs/)
  - **Windows**: Visual Studio Build Tools（C++ ビルドツール）
  - **Linux**: `pkg-config` および OpenSSL 開発ヘッダ
    ```bash
    # Ubuntu / Debian
    sudo apt install pkg-config libssl-dev
    ```

> **Note**: 本ツールの動作確認は Windows 環境でのみ行っており、Linux や macOS など Windows 以外の環境では動作未確認です。

## インストール・ビルド

### コンパイル済みバイナリを使う（ビルド不要）

[GitHub Releases（最新版）](https://github.com/YAMA33/regza-control/releases/latest) に各 OS 向けのコンパイル済みバイナリを公開しています。これを利用すれば、Rust の環境構築やビルドをスキップしてすぐに実行できます。

- **対応プラットフォーム**: Windows (`x86_64`)、macOS (`Apple Silicon / arm64`・`Intel / x86_64`)、Linux (`x86_64`・`ARM64`)

アーカイブには実行ファイル（`regza_control` / `regza_control.exe`）と `regza_config.yaml` が同梱されているため、任意のフォルダに展開してそのまま使用してください。

### ソースからビルドする

Windows / Linux / macOS 共通で `cargo` を使用します。

```bash
# リリースビルド（target/release/regza_control または target/release/regza_control.exe）
cargo build --release

# ユニットテストの実行
cargo test

# ~/.cargo/bin にインストール
cargo install --path .
```

> **Note**: `cargo install --path .` はバイナリのみをインストールします。別ディレクトリから実行する場合は、作業ディレクトリまたは実行ファイルと同じフォルダに `regza_config.yaml` を配置するか、`--config <PATH>` で指定してください。

## 使い方

### 1. テレビとのペアリング

テレビの IP アドレスまたはホスト名を `--host` で指定して実行します。

```bash
# IP アドレスを指定する場合
regza_control pair --host 192.168.1.10

# ホスト名を指定する場合
regza_control pair --host regza.local
```

テレビ画面に 4 桁の PIN が表示されるので入力すると、認証情報が `regza_creds.yaml` に保存されます。

※ `--host` を省略した場合は対話プロンプト（または環境変数 `REGZA_HOST` / `REGZA_IP`）から入力します。

#### `pair` コマンドのオプション一覧

| オプション | 説明 | デフォルト |
| :--- | :--- | :--- |
| `-t, --target <NAME>` | 登録するターゲット名（例: `living`、`bedroom`） | 環境変数 `REGZA_TARGET`、または対話入力（空欄で `default`） |
| `--default` | ペアリングしたターゲットをデフォルトに設定する | 初回登録時は自動でデフォルト設定 |
| `--host <HOST>` | テレビの IP アドレスまたはホスト名 | 環境変数 `REGZA_HOST` / `REGZA_IP`、または対話入力 |
| `--port <PORT>` | テレビの HTTPS API ポート番号 | `4430`（または環境変数 `REGZA_PORT`） |
| `--user-id <USER_ID>` | ペアリング用ユーザー ID（**ハイフン区切りの MAC アドレス形式を指定**、例: `AA-BB-CC-DD-EE-01`） | 環境変数 `REGZA_USER_ID`、または対話入力（空欄でランダム生成） |
| `-c, --creds <PATH>` | 認証情報の保存先パス | `regza_creds.yaml` |
| `-h, --help` | `pair` サブコマンドのヘルプを表示 | — |

全オプションを指定する例:

```bash
regza_control pair -t living --default --host 192.168.1.10 --port 4430 --user-id AA-BB-CC-DD-EE-01 -c regza_creds.yaml
```

### 2. リモコン操作・API 照会

```bash
# キー名を指定して送信（regza_config.yaml の key_map を参照）
regza_control power
regza_control vol_up
regza_control mute
regza_control display

# HDMI 入力切替（1〜4）
regza_control hdmi 1

# 生の IR キーコードを送信
regza_control raw 40BF0F

# 対応 API 一覧・再生状態の取得
regza_control support
regza_control status

# 任意の v2 API パスへ GET リクエスト
regza_control get /v2/remote/support

# 引数なしでヘルプと利用可能なキー一覧を表示
regza_control
```

### 3. 複数の REGZA を切り替えて操作・管理する

複数の REGZA テレビの認証情報は単一の `regza_creds.yaml` 内にターゲット名ごとにまとめて保存できます。ペアリング時に `-t`（または `--target`）で名前を付けて登録し、操作時に `-t`（または環境変数 `REGZA_TARGET`）で切り替えます。

```bash
# ターゲット名を付けて複数のテレビを regza_creds.yaml に登録
regza_control pair -t living --host 192.168.1.10
regza_control pair -t bedroom --host 192.168.1.11

# -t オプションで操作対象のテレビを切り替え（省略時はデフォルトを使用）
regza_control power
regza_control -t living power
regza_control -t bedroom vol_up

# 登録済みターゲットの一覧表示（* がデフォルト）
regza_control target list

# デフォルトターゲットの確認・切り替え
regza_control target default
regza_control target default bedroom

# ターゲットの削除
regza_control target remove bedroom
```

#### `target` サブコマンド一覧

| コマンド | エイリアス | 説明 |
| :--- | :--- | :--- |
| `regza_control target list` | `ls`（省略可） | 登録済みターゲットの一覧を表示 |
| `regza_control target default [<NAME>]` | `use` | デフォルトターゲットを表示・切り替え |
| `regza_control target remove <NAME>` | `rm`, `delete` | 指定したターゲットを認証ファイルから削除 |

### 4. Web GUI リモコン（バイナリ内蔵）

HTML/CSS/JS がバイナリに内蔵されているため、追加ファイルなしでブラウザから実物に近いリモコンレイアウトでの操作・ペアリング・複数テレビの切り替え・日本語/英語の言語切り替え（ブラウザの `localStorage` に記憶）ができます。`regza_config.yaml` に追加・削除したキーも自動で UI に反映されます（画面右上の「↻ 再読込」で即時反映）。

![REGZA Web リモコン（日本語 UI）](docs/images/webui_ja.png)

```bash
# ローカルで Web GUI を起動し、ブラウザを自動で開く
regza_control webui --open

# ポートを指定して起動
regza_control webui --port 8080

# 同じ LAN 内のスマホ・タブレットからもアクセス可能にする
regza_control webui --bind 0.0.0.0 --port 8080

# Web UI のデフォルト言語を指定して起動（auto / ja / en）
regza_control webui --lang en
```

#### `webui` コマンドのオプション一覧

| オプション | 説明 | デフォルト |
| :--- | :--- | :--- |
| `--bind <ADDR>` | バインドするアドレス（LAN 公開時は `0.0.0.0`） | `127.0.0.1` |
| `-p, --port <PORT>` | 待ち受けポート番号 | `8080` |
| `--open` | 起動時に既定のブラウザで Web UI を開く | 無効 |
| `--lang <LANG>` | Web UI のデフォルト言語（`auto` / `ja` / `en`）。画面上の言語切替（`localStorage` に保存）や `?lang=` クエリが優先されます | `auto` |
| `--web-dir <DIR>` | 内蔵 UI の代わりに外部ディレクトリの HTML/CSS/JS を配信 | 内蔵アセットを使用 |

### 共通オプション一覧

| オプション | 説明 | デフォルト |
| :--- | :--- | :--- |
| `-t, --target <NAME>` | 操作・登録対象のターゲット名（環境変数 `REGZA_TARGET` でも指定可） | `regza_creds.yaml` の `default` |
| `-c, --creds <PATH>` | 認証情報ファイルのパス | `regza_creds.yaml` |
| `--config <PATH>` | キーマップ定義ファイルのパス | `regza_config.yaml` |
| `-h, --help` | ヘルプを表示 | — |
| `-V, --version` | バージョンを表示 | — |

※ `-c` / `--config` を省略した場合、カレントディレクトリ → 実行ファイルと同じディレクトリの順で自動探索します。

## リモコンコード一覧

`regza_config.yaml` に定義されているコマンド名とリモコンコードの対応一覧です。`regza_control <コマンド名>` または `regza_control raw <コード>` で送信できます（機種によって非対応のコードがあります）。動作確認は 2025年モデルの REGZA で実施しています。

### 電源・タイマー

| コマンド名 | コード | 機能 | 備考 |
| :--- | :--- | :--- | :--- |
| `power` | `40BF12` | 電源（トグル） | 電源 ON / OFF 切替 |
| `power_on` | `40BF7E` | 電源 ON（ディスクリート） | トグルせず ON のみ（要待機設定） |
| `power_off` | `40BF7F` | 電源 OFF（ディスクリート） | トグルせず OFF のみ |

### 入力・放送

| コマンド名 | コード | 機能 | 備考 |
| :--- | :--- | :--- | :--- |
| `input` | `40BF0F` | 入力切替 | 入力切換メニュー表示／切替 |
| `hdmi1` | `40BE37` | HDMI 1 直接指定 | `regza_control hdmi 1` でも送信可 |
| `hdmi2` | `40BE38` | HDMI 2 直接指定 | `regza_control hdmi 2` でも送信可 |
| `hdmi3` | `40BE39` | HDMI 3 直接指定 | `regza_control hdmi 3` でも送信可 |
| `hdmi4` | `40BE3A` | HDMI 4 直接指定 | `regza_control hdmi 4` でも送信可 |
| `dttv` | `40BF7A` | 地デジ | 地上デジタル放送 |
| `bs` | `40BF7C` | BS | BS デジタル放送 |
| `cs` | `40BF7D` | CS | CS デジタル放送 |
| `bs4k` | `40BE7C` | BS 4K | BS 4K 放送 |
| `bscs` | `40BE7D` | BS/CS | BS/CS 放送 |
| `ch_no` | `40BF60` | CH番号 | チャンネル番号入力 |
| `ch_switch` | `40BF33` | チャンネル切り替え | |

### 基本操作・音量・チャンネル

| コマンド名 | コード | 機能 | 備考 |
| :--- | :--- | :--- | :--- |
| `vol_up` | `40BF1A` | 音量↑ | 音量を上げる |
| `vol_up_alt` | `40BF22` | 音量↑ | 音量を上げる（別コード） |
| `vol_down` | `40BF1E` | 音量↓ | 音量を下げる |
| `mute` | `40BF10` | 消音 | ミュート |
| `audio` | `40BF13` | 音声切り替え | 二ヶ国語・ステレオ等 |
| `clear_audio` | `40BE46` | クリア音声 | |
| `ch_up` | `40BF1B` | チャンネル↑ | 次のチャンネル |
| `ch_down` | `40BF1F` | チャンネル↓ | 前のチャンネル |

### ナビゲーション

| コマンド名 | コード | 機能 | 備考 |
| :--- | :--- | :--- | :--- |
| `up` | `40BF3E` | ↑ | カーソル上 |
| `down` | `40BF3F` | ↓ | カーソル下 |
| `left` | `40BF5F` | ← | カーソル左 |
| `right` | `40BF5B` | → | カーソル右 |
| `ok` | `40BF3D` | 決定 | 決定 / OK |
| `back` | `40BF3B` | 戻る | 前の画面に戻る |
| `exit` | `40BF3C` | 終了 | メニュー等を閉じる |

### 数字キー（1〜12）

| コマンド名 | コード | 機能 | 備考 |
| :--- | :--- | :--- | :--- |
| `1` | `40BF01` | 1 | チャンネル / 数字 1 |
| `2` | `40BF02` | 2 | チャンネル / 数字 2 |
| `3` | `40BF03` | 3 | チャンネル / 数字 3 |
| `4` | `40BF04` | 4 | チャンネル / 数字 4 |
| `5` | `40BF05` | 5 | チャンネル / 数字 5 |
| `6` | `40BF06` | 6 | チャンネル / 数字 6 |
| `7` | `40BF07` | 7 | チャンネル / 数字 7 |
| `8` | `40BF08` | 8 | チャンネル / 数字 8 |
| `9` | `40BF09` | 9 | チャンネル / 数字 9 |
| `10` | `40BF0A` | 10 | チャンネル / 数字 10 |
| `11` | `40BF0B` | 11 | チャンネル / 数字 11 |
| `12` | `40BF0C` | 12 | チャンネル / 数字 12 |

### メニュー・表示・番組表・カラーボタン

| コマンド名 | コード | 機能 | 備考 |
| :--- | :--- | :--- | :--- |
| `display` | `40BF1C` | 画面表示 | 番組情報・画面表示 |
| `guide` | `40BF6E` | 番組表 | 電子番組表（EPG）表示 |
| `timeshift` | `40BE35` | 過去番組表 | |
| `marugoto_ch` | `40BF26` | まるごとch | |
| `program_guide` | `40BE64` | 番組ガイド | |
| `prg_desc` | `40BF71` | 番組説明 | 番組詳細説明を表示 |
| `settings` | `40BFD0` | 設定メニュー | 設定メニューを開く |
| `home` | `40BFC4` | ホーム | ホーム画面 |
| `home_alt` | `40BFC5` | ホーム | ホーム画面（別コード） |
| `config` | `40BF27` | 操作/設定 | 操作/設定メニュー |
| `multi_screen` | `40BF29` | 2画面 | 2画面表示 |
| `voice` | `40BE45` | ボイス | レグザAIボイス機能利用設定の表示 |
| `d_data` | `43BC14` | dデータ | データ放送 |
| `subtitle` | `43BC52` | 字幕 | 字幕表示切替 |
| `my_choice` | `40BE71` | My.Choice | |
| `blue` | `40BF73` | 青 | カラーボタン（青） |
| `red` | `40BF74` | 赤 | カラーボタン（赤） |
| `green` | `40BF75` | 緑 | カラーボタン（緑） |
| `yellow` | `40BF76` | 黄 | カラーボタン（黄） |

### 録画・再生操作

| コマンド名 | コード | 機能 | 備考 |
| :--- | :--- | :--- | :--- |
| `rec` | `40BF86` | 録画 | 録画開始 |
| `rec_list` | `40BE28` | 録画リスト | 録画番組一覧を表示 |
| `play` | `40BE2D` | 再生 | 再生開始 |
| `pause` | `40BF50` | 一時停止(静止) | 一時停止 / 静止画 |
| `stop` | `40BE2B` | 停止 | 再生・録画停止 |
| `rew` | `40BE2C` | 巻き戻し | 早戻し |
| `ff` | `40BE2E` | 早送り | 早送り |
| `right2` | `40BE22` | →→(30秒送り) | 30秒スキップ |
| `left2` | `40BE23` | ←←(10秒戻し) | 10秒バック |
| `next_chapter` | `40BE26` | 早送りスキップ | チャプター送り / スキップ |
| `prev_chapter` | `40BE27` | 戻るスキップ | チャプター戻し / スキップ |
| `up2` | `40BE20` | ↑↑ | ページ送り / 特殊カーソル上 |
| `down2` | `40BE21` | ↓↓ | ページ戻し / 特殊カーソル下 |
| `jump_start` | `40BE47` | 始めにジャンプ | |
| `zanmai` | `40BE4C` | ざんまい | ざんまいスマートアクセス |
| `zanmai_alt` | `40BE34` | ざんまい | ざんまいスマートアクセス（別コード） |
| `scene_list` | `40BE4D` | シーンリスト／出演者 | シーン検索 |

### ネット動画・アプリ

| コマンド名 | コード | 機能 | 備考 |
| :--- | :--- | :--- | :--- |
| `wowow` | `40BF93` | WOWOW オンデマンド | |
| `nhk_one` | `40BF94` | NHK ONE | |
| `tver` | `40BF95` | TVer | |
| `disney_plus` | `40BF96` | Disney+ | |
| `net_vision` | `40BF97` | Net-VISION | |
| `hulu` | `40BF98` | hulu | |
| `u_next` | `40BF99` | U-NEXT | |
| `dazn` | `40BF9A` | DAZN | |
| `netflix` | `40BF9D` | Netflix | |
| `fod` | `40BF9E` | FOD | |
| `youtube` | `40BF2F` | YouTube | |
| `abema` | `40BFD7` | ABEMA | |
| `amazon_video` | `40BFDE` | Amazon Video | |

## 通信プロトコル

HTTPS（ポート `4430`）・ペアリング時の暗号処理（PBKDF2-HMAC-SHA1 / AES-128-CBC）・HTTP Digest 認証・API エンドポイントの詳細については、[通信プロトコル仕様（docs/protocol.ja.md）](docs/protocol.ja.md)を参照してください。

## ファイル構成

- `src/` — Rust ソースコード
- `web/` — バイナリ内蔵 Web GUI アセット（`index.html`・`style.css`・`app.js`・`locales/`）
- `docs/` — 通信プロトコル仕様ドキュメント（`protocol.ja.md` / `protocol.md`）および README 用画像（`images/`）
- `regza_config.yaml` — リモコンキー名とコードの対応表
- `regza_creds.yaml` — ペアリングで生成される認証情報（`.gitignore` 対象）

## ライセンス

MIT License — 詳細は [LICENSE](LICENSE) を参照してください。
