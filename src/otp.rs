use anyhow::{Result, bail};
use totp_rs::{Algorithm, Secret, TOTP};
use zeroize::Zeroizing;

pub fn parse(value: &str, label: &str) -> Result<TOTP> {
    let totp = if value.starts_with("otpauth://") {
        TOTP::from_url(value).map_err(|_| anyhow::anyhow!("Invalid TOTP URI"))?
    } else {
        let normalized = Zeroizing::new(
            value
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_uppercase(),
        );
        let secret = Secret::Encoded(normalized.to_string())
            .to_bytes()
            .map_err(|_| anyhow::anyhow!("Invalid Base32 secret"))?;
        TOTP::new(Algorithm::SHA1, 6, 1, 30, secret, None, label.to_owned())
            .map_err(|_| anyhow::anyhow!("Secret must contain at least 128 bits"))?
    };
    if !(6..=8).contains(&totp.digits) || totp.step == 0 || totp.step > 300 {
        bail!("Use 6–8 digits and a period between 1 and 300 seconds");
    }
    Ok(totp)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc6238_vectors() {
        for (algorithm, secret, expected) in [
            ("SHA1", "12345678901234567890", "94287082"),
            ("SHA256", "12345678901234567890123456789012", "46119246"),
            (
                "SHA512",
                "1234567890123456789012345678901234567890123456789012345678901234",
                "90693936",
            ),
        ] {
            let encoded = Secret::Raw(secret.as_bytes().to_vec())
                .to_encoded()
                .to_string();
            let uri = format!(
                "otpauth://totp/test?secret={encoded}&algorithm={algorithm}&digits=8&period=30"
            );
            assert_eq!(parse(&uri, "test").unwrap().generate(59), expected);
        }
    }
}
