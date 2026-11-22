# SafeSQL向け変更

このディレクトリは crates.io の `sqlx-sqlite` 0.8.6 のソースです。ライセンスは同梱の `LICENSE-MIT` と `LICENSE-APACHE` を参照してください。

`LockedSqliteHandle::in_transaction` の公開範囲を変更し、既存の安全な状態取得関数をアプリから呼べるようにしています。関数の実装は上流版のままで、独自の `unsafe` は追加していません。上流版に更新するときは、同一接続での手動トランザクション、自動ロールバックおよび結果取得中断後の実DB試験を再確認してください。
