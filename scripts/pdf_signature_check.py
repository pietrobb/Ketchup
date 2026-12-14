"""Sign a PDF the way a qualified electronic signature (KEP) is added, and check it.

Usage: pdf_signature_check.py <unsigned.pdf> <signed.pdf>

A permit set is signed by appending a PAdES signature as an incremental update
(permit WP-1.10). This signs <unsigned.pdf> that way with pyHanko into <signed.pdf>,
then validates the signature: it must be intact, trusted, cover the whole file
and find no change to the signed revision. The key and its certificate are made
for this run alone, so the check needs no signing card and holds no secret.
Exits 1 and prints the validation status when the signature does not hold.
"""

import datetime
import sys

from asn1crypto import keys, x509
from cryptography import x509 as cx509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import NameOID
from pyhanko.pdf_utils.incremental_writer import IncrementalPdfFileWriter
from pyhanko.pdf_utils.reader import PdfFileReader
from pyhanko.sign import fields, signers
from pyhanko.sign.diff_analysis import ModificationLevel
from pyhanko.sign.validation import validate_pdf_signature
from pyhanko.sign.validation.status import SignatureCoverageLevel
from pyhanko_certvalidator import ValidationContext
from pyhanko_certvalidator.registry import SimpleCertificateStore


def signing_identity():
    """A fresh RSA key and a self-signed certificate allowed to sign documents."""
    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = cx509.Name([cx509.NameAttribute(NameOID.COMMON_NAME, "Ketchup KEP test")])
    now = datetime.datetime.now(datetime.timezone.utc)
    certificate = (
        cx509.CertificateBuilder()
        .subject_name(name)
        .issuer_name(name)
        .public_key(key.public_key())
        .serial_number(cx509.random_serial_number())
        .not_valid_before(now - datetime.timedelta(days=1))
        .not_valid_after(now + datetime.timedelta(days=1))
        .add_extension(
            cx509.KeyUsage(
                digital_signature=True,
                content_commitment=True,
                key_encipherment=False,
                data_encipherment=False,
                key_agreement=False,
                key_cert_sign=False,
                crl_sign=False,
                encipher_only=False,
                decipher_only=False,
            ),
            critical=True,
        )
        .sign(key, hashes.SHA256())
    )
    cert = x509.Certificate.load(certificate.public_bytes(serialization.Encoding.DER))
    private = keys.PrivateKeyInfo.load(
        key.private_bytes(
            serialization.Encoding.DER,
            serialization.PrivateFormat.PKCS8,
            serialization.NoEncryption(),
        )
    )
    return cert, private


def main(unsigned, signed):
    cert, private = signing_identity()
    signer = signers.SimpleSigner(
        signing_cert=cert,
        signing_key=private,
        cert_registry=SimpleCertificateStore.from_certs([cert]),
    )
    metadata = signers.PdfSignatureMetadata(
        field_name="Signature1", subfilter=fields.SigSeedSubFilter.PADES
    )
    with open(unsigned, "rb") as source, open(signed, "wb") as target:
        signers.sign_pdf(
            IncrementalPdfFileWriter(source), metadata, signer=signer, output=target
        )
    with open(signed, "rb") as source:
        signatures = PdfFileReader(source).embedded_signatures
        if len(signatures) != 1:
            print(f"{signed}: {len(signatures)} signatures instead of 1")
            return 1
        status = validate_pdf_signature(
            signatures[0], ValidationContext(trust_roots=[cert])
        )
    holds = (
        status.intact
        and status.valid
        and status.trusted
        and status.coverage == SignatureCoverageLevel.ENTIRE_FILE
        and status.modification_level == ModificationLevel.NONE
    )
    print(
        f"intact={status.intact} valid={status.valid} trusted={status.trusted} "
        f"coverage={status.coverage.name} modifications={status.modification_level.name}"
    )
    return 0 if holds else 1


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    sys.exit(main(sys.argv[1], sys.argv[2]))
