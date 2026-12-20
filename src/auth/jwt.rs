//! ID token verification against a JWKS document (RS256).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::Deserialize;

use super::AuthError;

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

impl Audience {
    fn contains(&self, client_id: &str) -> bool {
        match self {
            Self::One(v) => v == client_id,
            Self::Many(list) => list.iter().any(|v| v == client_id),
        }
    }
}

#[derive(Debug, Deserialize)]
pub struct Claims {
    pub iss: String,
    pub sub: String,
    aud: Audience,
    pub exp: i64,
    #[serde(default)]
    pub nonce: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub preferred_username: Option<String>,
}

fn decode_part(part: &str) -> Result<Vec<u8>, AuthError> {
    URL_SAFE_NO_PAD
        .decode(part.as_bytes())
        .map_err(|_| AuthError::InvalidToken)
}

fn normalized(value: &str) -> &str {
    value.trim_end_matches('/')
}

/// Verify signature, issuer, audience, expiry and nonce before trusting any
/// claim from the ID token.
pub fn verify_id_token(
    id_token: &str,
    jwks: &serde_json::Value,
    expected_issuer: &str,
    client_id: &str,
    expected_nonce: &str,
    now: i64,
) -> Result<Claims, AuthError> {
    let mut parts = id_token.split('.');
    let (Some(header_b64), Some(payload_b64), Some(sig_b64), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(AuthError::InvalidToken);
    };
    let header: serde_json::Value =
        serde_json::from_slice(&decode_part(header_b64)?).map_err(|_| AuthError::InvalidToken)?;
    if header.get("alg").and_then(|v| v.as_str()) != Some("RS256") {
        return Err(AuthError::InvalidToken);
    }
    let kid = header.get("kid").and_then(|v| v.as_str());
    let key = select_key(jwks, kid)?;
    let n = decode_part(
        key.get("n")
            .and_then(|v| v.as_str())
            .ok_or(AuthError::InvalidToken)?,
    )?;
    let e = decode_part(
        key.get("e")
            .and_then(|v| v.as_str())
            .ok_or(AuthError::InvalidToken)?,
    )?;
    let signature = decode_part(sig_b64)?;
    let signing_input = format!("{header_b64}.{payload_b64}");
    let components = ring::signature::RsaPublicKeyComponents { n: &n, e: &e };
    components
        .verify(
            &ring::signature::RSA_PKCS1_2048_8192_SHA256,
            signing_input.as_bytes(),
            &signature,
        )
        .map_err(|_| AuthError::InvalidToken)?;

    let claims: Claims =
        serde_json::from_slice(&decode_part(payload_b64)?).map_err(|_| AuthError::InvalidToken)?;
    if normalized(&claims.iss) != normalized(expected_issuer) {
        return Err(AuthError::InvalidToken);
    }
    if !claims.aud.contains(client_id) {
        return Err(AuthError::InvalidToken);
    }
    if claims.exp <= now {
        return Err(AuthError::InvalidToken);
    }
    if claims.sub.trim().is_empty() {
        return Err(AuthError::InvalidToken);
    }
    match claims.nonce.as_deref() {
        Some(nonce) if nonce == expected_nonce => {}
        _ => return Err(AuthError::InvalidToken),
    }
    Ok(claims)
}

fn select_key<'a>(
    jwks: &'a serde_json::Value,
    kid: Option<&str>,
) -> Result<&'a serde_json::Value, AuthError> {
    let keys = jwks
        .get("keys")
        .and_then(|k| k.as_array())
        .ok_or(AuthError::InvalidToken)?;
    let usable = keys.iter().filter(|key| {
        key.get("kty").and_then(|v| v.as_str()) == Some("RSA")
            && key.get("n").is_some()
            && key.get("e").is_some()
    });
    if let Some(kid) = kid {
        let mut matched = keys.iter().filter(|key| {
            key.get("kid").and_then(|v| v.as_str()) == Some(kid)
                && key.get("kty").and_then(|v| v.as_str()) == Some("RSA")
        });
        if let Some(key) = matched.next() {
            return Ok(key);
        }
        return Err(AuthError::InvalidToken);
    }
    usable.into_iter().next().ok_or(AuthError::InvalidToken)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use ring::signature::KeyPair as _;
    use sha2::{Digest, Sha256};

    fn b64(data: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(data)
    }

    /// Build a throwaway RSA key pair with `ring` and return (signing key,
    /// public components, `n`, `e`) so tests can sign real RS256 tokens.
    fn test_key() -> (ring::signature::RsaKeyPair, Vec<u8>, Vec<u8>) {
        // ring cannot generate RSA keys; use a fixed small test key generated
        // once with openssl and embedded here in PKCS#8 hex.
        let der_hex = TEST_KEY_DER;
        let bytes: Vec<u8> = (0..der_hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&der_hex[i..i + 2], 16).unwrap())
            .collect();
        let pair = ring::signature::RsaKeyPair::from_pkcs8(&bytes).unwrap();
        let public = pair.public_key().as_ref().to_vec();
        let (n, e) = rsa_public_components(&public).unwrap();
        (pair, n, e)
    }

    fn rsa_public_components(der: &[u8]) -> Result<(Vec<u8>, Vec<u8>), ()> {
        // SubjectPublicKeyInfo: SEQUENCE { AlgorithmIdentifier, BIT STRING }
        fn read_len(data: &[u8], i: &mut usize) -> Option<usize> {
            let first = *data.get(*i)?;
            *i += 1;
            if first & 0x80 == 0 {
                Some(first as usize)
            } else {
                let count = (first & 0x7f) as usize;
                let mut len = 0usize;
                for _ in 0..count {
                    len = (len << 8) | *data.get(*i)? as usize;
                    *i += 1;
                }
                Some(len)
            }
        }
        fn read_tlv<'a>(data: &'a [u8], i: &mut usize) -> Option<(u8, &'a [u8])> {
            let tag = *data.get(*i)?;
            *i += 1;
            let len = read_len(data, i)?;
            let body = data.get(*i..*i + len)?;
            *i += len;
            Some((tag, body))
        }
        let mut i = 0;
        let (tag, outer) = read_tlv(der, &mut i).ok_or(())?;
        if tag != 0x30 {
            return Err(());
        }
        // ring serializes the public key as PKCS#1 (SEQUENCE { n, e }), but
        // accept SubjectPublicKeyInfo as well.
        let is_spki = outer.first() == Some(&0x30);
        let key_seq: &[u8] = if is_spki {
            let mut j = 0;
            let _alg = read_tlv(outer, &mut j).ok_or(())?;
            let (bit_tag, bits) = read_tlv(outer, &mut j).ok_or(())?;
            if bit_tag != 0x03 || bits.first() != Some(&0) {
                return Err(());
            }
            let mut k = 0;
            let (seq_tag, seq) = read_tlv(&bits[1..], &mut k).ok_or(())?;
            if seq_tag != 0x30 {
                return Err(());
            }
            seq
        } else {
            outer
        };
        let mut m = 0;
        let (_, n) = read_tlv(key_seq, &mut m).ok_or(())?;
        let (_, e) = read_tlv(key_seq, &mut m).ok_or(())?;
        let strip = |b: &[u8]| -> Vec<u8> {
            let mut s = b;
            while s.len() > 1 && s[0] == 0 {
                s = &s[1..];
            }
            s.to_vec()
        };
        Ok((strip(n), strip(e)))
    }

    // PKCS#8 DER for a 2048-bit RSA key (test-only, not a secret).
    const TEST_KEY_DER: &str = "308204be020100300d06092a864886f70d0101010500048204a8308204a40201000282010100bbf32808d54c3f4ee2a12cf20508985d07f6460f91379431acfbacba43e3d7f36b990d2149c44daabbf42c60c139b664c4fe37686d2de994d1caadc146209035ee08f1823086822c9f9131ba86a822f9fe8c5e4416376ce1b2b45a6bfca7eff06ac8266acd32d6d5e9e6109a3a5b009896f5386146114ca058f1dd4711176ccf7500b95b5555dd370d549b19508c42e1f15507a1de1d298b88f4c6660f30e6ac3e083a90ea4a3fae85fa22946ea9218488464b78d9c5c2f8dd9b1b9c0b08400937a94d329179e999b2218a38fcad8c98903c65e87f02d752eba35d4bc0a10dea738de89d9f269d335313a515b0c7239d70efa0ea64103b82a03d8b6d362ee3050203010001028201000cf8947226f2fc13dab8fd5eac36c239cf6a1c13ddcadc67cb94a895c7f2d797ead1d551ba0dcf14b74e7c13e7049a3572514a1678a1cdc847173f5917ee238db942603fd824a6f8b89574680ca6da17c48d15975f8223e49ffe3eec4b739feff36aa1ee1bd5c44a5f39fbba2d1dfe8349631de8e6aff1c8c782aa545f2b5847605fde76496c32edbaaa48db5b3e4080e8bd2cf8c6259d26d9d86ea378367c6ce810f2d0329ae4ef47b6decc07a7c42a018760060dd4b06e14d15800ce811e4450e8c89448d209564fef3561780d95e369ab4bb3c707d4314d40c975b17997514bb9de84bab731290e49e8a737147e366975832fb418dd21de634cf2020f9f9902818100e206746a7eb3b086679cb1e06a030da834818ed562a2e1592cef9c14d3116c6c7ab8828de18920113e8f477c4cd4a0b739af54635d8bb0ac00cc1560ec2f3d30ae48757b199a30f8a63b7e7d84c9e0f3a1571d240a4ed28ba8a3576386d4c4d3949e54a220b95cefaceacc8740c014cb0b14dc8a6e0f9b6543d2d59a257f6be902818100d4e00b4d95c8bb9519e18a200d49810adbc95a1d5802723e5979da685145415f1b23e5d9a0427a3069d13eea47656a6cb2987b21ed4105f83630a80c6305d065121eac23c77e2ba670f1991d8992eed7ee8c8843b45bd7521659ef7013634656223d23deabbea78d1628fb353527e4aeeff20f38c0f0b3f57c15b232deef78bd02818100b1f036f227f13a8575486cd8a95ce2018be47b180e61005b7dfedcb7a03ad54ac98a3c6d8a22b3f61f7418e9086b54632aac9718eaea301a193e918e0e225a5fdab4fc97fedddeb3c1da90882c63ea0ea2f3bbe345a22c2afa862d24135fa9dc8fe1ddeb0d2c20b8273f69e908d6af07f21f68482ac16aaadc2c3d30ef58531102818100bfe7ae28e6540ccf3082c3ab7b6efd3715c66247bbd490bb269c9449a0a267795e95311bccbec13aadda65f67c20b01d87afb0a978223b487549cde544cbb3ffb9a30f1a3e38bf0f1018ad2914a1f251958af938d7fa479587f2d1c8dea18b8210e1bf5978c8aa71a53d92a177e71be09d0d41adaf3a0f71c9c8215a7ce1b39d02818047af3f940bf7e413fe830cbcf2034f0d1fd9a71e338f4a7625bade06b609c01d4a6d4a4a5cf5d4e039d745d7281f39dc8dc08d8b3dd0de3b20fd04103d2d08b1940b7ff478e9d45c870bcc95e56eaa36899b86e1b6f494f70d474cc6171053ab6bb40f30e1a6f45c6a85a3aa71a830d7d5950cf8595bfb152537e950abb33e4d";

    fn sign_token(pair: &ring::signature::RsaKeyPair, claims: &serde_json::Value) -> String {
        let header = serde_json::json!({"alg":"RS256","typ":"JWT","kid":"k1"});
        let h = b64(&serde_json::to_vec(&header).unwrap());
        let p = b64(&serde_json::to_vec(claims).unwrap());
        let input = format!("{h}.{p}");
        let rng = ring::rand::SystemRandom::new();
        let mut sig = vec![0u8; pair.public().modulus_len()];
        pair.sign(
            &ring::signature::RSA_PKCS1_SHA256,
            &rng,
            input.as_bytes(),
            &mut sig,
        )
        .unwrap();
        format!("{input}.{}", b64(&sig))
    }

    fn jwks_for(n: &[u8], e: &[u8]) -> serde_json::Value {
        serde_json::json!({"keys":[{"kty":"RSA","kid":"k1","alg":"RS256","use":"sig","n":b64(n),"e":b64(e)}]})
    }

    #[test]
    fn verifies_a_real_rs256_token_and_rejects_wrong_claims() {
        let (pair, n, e) = test_key();
        let jwks = jwks_for(&n, &e);
        let now = 2_000_000_000;
        let claims = serde_json::json!({
            "iss":"https://example.clerk.accounts.dev",
            "sub":"user_123",
            "aud":"client_abc",
            "exp": now + 3600,
            "nonce":"n1",
            "email":"a@example.com"
        });
        let token = sign_token(&pair, &claims);
        let verified = verify_id_token(
            &token,
            &jwks,
            "https://example.clerk.accounts.dev/",
            "client_abc",
            "n1",
            now,
        )
        .unwrap();
        assert_eq!(verified.sub, "user_123");
        assert_eq!(verified.email.as_deref(), Some("a@example.com"));

        // Wrong nonce
        assert!(
            verify_id_token(
                &token,
                &jwks,
                "https://example.clerk.accounts.dev",
                "client_abc",
                "other",
                now
            )
            .is_err()
        );
        // Wrong audience
        assert!(
            verify_id_token(
                &token,
                &jwks,
                "https://example.clerk.accounts.dev",
                "other",
                "n1",
                now
            )
            .is_err()
        );
        // Wrong issuer
        assert!(
            verify_id_token(
                &token,
                &jwks,
                "https://evil.example",
                "client_abc",
                "n1",
                now
            )
            .is_err()
        );
        // Expired
        assert!(
            verify_id_token(
                &token,
                &jwks,
                "https://example.clerk.accounts.dev",
                "client_abc",
                "n1",
                now + 7200
            )
            .is_err()
        );
        // Tampered payload
        let mut parts: Vec<&str> = token.split('.').collect();
        let bad_payload = b64(&serde_json::to_vec(&serde_json::json!({
            "iss":"https://example.clerk.accounts.dev","sub":"user_999","aud":"client_abc","exp": now+3600,"nonce":"n1"
        })).unwrap());
        parts[1] = &bad_payload;
        let tampered = parts.join(".");
        assert!(
            verify_id_token(
                &tampered,
                &jwks,
                "https://example.clerk.accounts.dev",
                "client_abc",
                "n1",
                now
            )
            .is_err()
        );
    }

    // Digest helper retained for potential future test signatures.
    #[allow(dead_code)]
    fn _digest(data: &[u8]) -> Vec<u8> {
        Sha256::digest(data).to_vec()
    }
}
