use exact_app::Error;
use exact_types::NormalizeOptions;

#[derive(Default)]
struct ItemCode;

exact_app::export!(ItemCode: normalize);

impl ItemCode {
    async fn normalize(&self, args: NormalizeOptions) -> Result<String, Error> {
        Ok(args.value.trim().to_ascii_uppercase())
    }
}
