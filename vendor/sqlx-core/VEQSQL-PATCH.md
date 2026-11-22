# SQLx Core 0.8.6

This is the unmodified crates.io source distribution except for the TLS code in
`src/net/tls/tls_rustls.rs`. SQLx VerifyCa is supposed to verify the certificate
chain and omit DNS/IP identity checks. Accept both rustls hostname mismatch
variants after the chain has passed. Also reject a supplied PEM that contains
no certificates instead of silently using the default trust roots.
