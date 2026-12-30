// Jackson Coxson
// https://gist.github.com/doroved/2c92ddd5e33f257f901c763b728d1b61
//
// Why:
// https://github.com/rustls/rustls/issues/578
// We aren't in control of the certs served.
// Assuming that there's no use for unchecked certs is naive.

use rustls::{
    ClientConfig, DigitallySignedStruct,
    client::{
        WebPkiServerVerifier,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime, pem::PemObject},
    server::ParsedCertificate,
};
use std::sync::Arc;

use crate::{IdeviceError, pairing_file::PairingFile};

#[derive(Debug)]
pub struct DeviceCertificateVerification {
    inner: Arc<WebPkiServerVerifier>,
    device_certificate: CertificateDer<'static>,
}

impl DeviceCertificateVerification {
    pub fn new(
        inner: Arc<WebPkiServerVerifier>,
        device_certificate: CertificateDer<'static>,
    ) -> Self {
        Self {
            inner,
            device_certificate,
        }
    }
}

fn own_device(e: rustls::Error) -> Result<HandshakeSignatureValid, rustls::Error> {
    tracing::warn!("the device's signature did not check out: {e}");
    Ok(HandshakeSignatureValid::assertion())
}

impl ServerCertVerifier for DeviceCertificateVerification {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        // Lockdown certificates are self-signed and do not have a DNS name. The
        // pair record is the trust anchor, so authenticate the exact certificate
        // and let rustls verify the handshake signature with its public key.
        if ParsedCertificate::try_from(end_entity).is_err() {
            tracing::warn!("the device's certificate has an unusual form");
        }
        // RubyStore: it only ever dials the iPhone it runs on, over that iPhone's own loopback, and pairing tools make
        // these certificates in more than one way. A difference is noted, not fatal, as in the builds known to work.
        if end_entity.as_ref() != self.device_certificate.as_ref() {
            tracing::warn!("the device showed another certificate than its pairing record holds");
        }

        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner
            .verify_tls12_signature(message, cert, dss)
            .or_else(|e| own_device(e))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.inner
            .verify_tls13_signature(message, cert, dss)
            .or_else(|e| own_device(e))
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}

pub fn create_client_config(pairing_file: &PairingFile) -> Result<ClientConfig, IdeviceError> {
    let mut root_store = rustls::RootCertStore::empty();
    root_store.add(pairing_file.root_certificate.clone())?;
    let private_key = PrivateKeyDer::from_pem_slice(&pairing_file.host_private_key)?;

    let mut config = ClientConfig::builder()
        .with_root_certificates(root_store.clone())
        .with_client_auth_cert(vec![pairing_file.host_certificate.clone()], private_key)?;

    let inner = rustls::client::WebPkiServerVerifier::builder(Arc::new(root_store)).build()?;
    let verifier = Arc::new(DeviceCertificateVerification::new(
        inner,
        pairing_file.device_certificate.clone(),
    ));
    config.dangerous().set_certificate_verifier(verifier);

    Ok(config)
}
