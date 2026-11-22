use crate::{error::Error, numeric::Numeric, sql_read_bytes::SqlReadBytes, ColumnData};

pub(crate) async fn decode<R>(src: &mut R, len: u8) -> crate::Result<ColumnData<'static>>
where
    R: SqlReadBytes + Unpin,
{
    let res = match len {
        0 => ColumnData::Numeric(None),
        4 => ColumnData::Numeric(Some(Numeric::new_with_scale(
            i128::from(src.read_i32_le().await?),
            4,
        ))),
        8 => ColumnData::Numeric(Some(Numeric::new_with_scale(
            {
                let high = src.read_i32_le().await? as i64;
                let low = src.read_u32_le().await? as i64;

                i128::from((high << 32) | low)
            },
            4,
        ))),
        _ => {
            return Err(Error::Protocol(
                format!("money: length of {} is invalid", len).into(),
            ))
        }
    };

    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sql_read_bytes::test_utils::IntoSqlReadBytes;
    use crate::tds::codec::{
        BaseMetaDataColumn, FixedLenType, TypeInfo, VarLenContext, VarLenType,
    };
    use bytes::{BufMut, BytesMut};

    #[tokio::test]
    async fn fixed_point_money_decodes_without_precision_loss() {
        for raw in [i64::MIN, -12_345, -1, 0, 1, 12_345, i64::MAX] {
            let mut bytes = BytesMut::new();
            bytes.put_i32_le((raw >> 32) as i32);
            bytes.put_u32_le(raw as u32);
            let value = decode(&mut bytes.into_sql_read_bytes(), 8).await.unwrap();
            match value {
                ColumnData::Numeric(Some(value)) => {
                    assert_eq!(value.value(), i128::from(raw));
                    assert_eq!(value.scale(), 4);
                }
                other => panic!("unexpected value: {other:?}"),
            }
        }
        for raw in [i32::MIN, -1, 0, 1, i32::MAX] {
            let mut bytes = BytesMut::new();
            bytes.put_i32_le(raw);
            let value = decode(&mut bytes.into_sql_read_bytes(), 4).await.unwrap();
            match value {
                ColumnData::Numeric(Some(value)) => {
                    assert_eq!(value.value(), i128::from(raw));
                    assert_eq!(value.scale(), 4);
                }
                other => panic!("unexpected value: {other:?}"),
            }
        }
        assert!(matches!(
            decode(&mut BytesMut::new().into_sql_read_bytes(), 0)
                .await
                .unwrap(),
            ColumnData::Numeric(None)
        ));
        assert!(decode(&mut BytesMut::new().into_sql_read_bytes(), 3)
            .await
            .is_err());
    }

    #[tokio::test]
    async fn money_type_metadata_drives_exact_and_null_decoding() {
        for (ty, len, raw) in [
            (TypeInfo::FixedLen(FixedLenType::Money), 8u8, i64::MIN),
            (
                TypeInfo::FixedLen(FixedLenType::Money4),
                4,
                i64::from(i32::MIN),
            ),
            (
                TypeInfo::VarLenSized(VarLenContext::new(VarLenType::Money, 8, None)),
                8,
                i64::MAX,
            ),
            (
                TypeInfo::VarLenSized(VarLenContext::new(VarLenType::Money, 4, None)),
                4,
                i64::from(i32::MAX),
            ),
        ] {
            let mut bytes = BytesMut::new();
            if matches!(ty, TypeInfo::VarLenSized(_)) {
                bytes.put_u8(len);
            }
            if len == 8 {
                bytes.put_i32_le((raw >> 32) as i32);
                bytes.put_u32_le(raw as u32);
            } else {
                bytes.put_i32_le(raw as i32);
            }
            let value = ColumnData::decode(&mut bytes.into_sql_read_bytes(), &ty)
                .await
                .unwrap();
            match value {
                ColumnData::Numeric(Some(value)) => {
                    assert_eq!(value.value(), i128::from(raw));
                    assert_eq!(value.scale(), 4);
                }
                other => panic!("unexpected value: {other:?}"),
            }
            let metadata = BaseMetaDataColumn {
                flags: Default::default(),
                ty,
            };
            assert!(matches!(metadata.null_value(), ColumnData::Numeric(None)));
        }
        for len in [4, 8] {
            let ty = TypeInfo::VarLenSized(VarLenContext::new(VarLenType::Money, len, None));
            let value =
                ColumnData::decode(&mut BytesMut::from(&[0u8][..]).into_sql_read_bytes(), &ty)
                    .await
                    .unwrap();
            assert!(matches!(value, ColumnData::Numeric(None)));
        }
    }
}
