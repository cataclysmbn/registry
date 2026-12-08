---
layout: base.tsx
title: Mod投稿
id: docs-submit
lang: ja
url: /docs/submit/
---

# レジストリへModを投稿する

以下の手順でModを登録できます。

## 事前準備

- ModはGitHub（または他のgitホスト）で公開されている必要があります。
- GitHubアカウントが必要です。

## かんたん投稿

forkや自分でのPull Requestは不要です。

1. [Manifest Generator](/ja/docs/generator/) に入力します。
2. **コピー** の隣の **投稿** をクリックすると、新しいタブでマニフェスト入力済みの `registry-index` のIssue作成画面が開きます。求められたらサインインします。
3. **Create** をクリックします。Issueは公開されます。ボットがマニフェストとURLを検証し、Issueを閉じるPull Requestを作成します。
4. メンテナーがPull Requestをレビューしてマージします。次のサイトビルド後にModがサイトに表示されます。

検証に失敗した場合は、ボットがエラーをIssueにコメントします。Issueのマニフェストを修正すると、編集のたびにボットが再検証します。

マニフェストが長すぎてリンクに収まらない場合、Issue作成画面は空で開きます。**コピー** をクリックして、**Manifest** 欄に貼り付けてください。

以下はPull Requestを自分で作成する手順です。

## ステップ1: registry-indexをfork

1. [github.com/cataclysmbn/registry-index](https://github.com/cataclysmbn/registry-index) を開く
2. **Fork** をクリック

## ステップ2: マニフェスト作成

### 方法A: Webジェネレーター（推奨）

[Manifest Generator](/ja/docs/generator/) を使うと、入力支援とGitHub情報の自動取得ができます。

### 方法B: CLI fetch コマンド

```bash
git clone https://github.com/cataclysmbn/registry.git
git clone https://github.com/YOUR_USERNAME/registry-index.git
cd registry

# Rust が必要です: https://rustup.rs
cargo run --release -- fetch https://github.com/yourname/your-mod -o ../registry-index/manifests
# または
cargo run --release -- fetch yourname/your-mod -o ../registry-index/manifests
```

### 方法C: 手動作成

`registry-index/manifests/your_mod_id.yaml` を作成し、必要フィールドを記入します。

## ステップ3: マニフェスト検証

```bash
cargo run --release -- validate registry-index/manifests/your_mod_id.yaml
cargo run --release -- check-urls registry-index/manifests/your_mod_id.yaml
```

## ステップ4: Pull Request 作成

1. `registry-index` forkでマニフェストをコミット
2. fork先へpush
3. `cataclysmbn/registry-index`へPull Requestを作成

## 補足

- 必須フィールド: `schema_version`, `id`, `display_name`, `short_description`, `author`, `license`, `version`, `source.type`, `source.url`
- Modpack内Modは `source.extract_path` を指定してください。
- 自動更新を使う場合は `autoupdate` ブロックを追加してください。
