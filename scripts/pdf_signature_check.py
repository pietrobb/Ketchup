"""Sign a PDF the way a qualified electronic signature (KEP) is added, and check it.

Usage: pdf_signature_check.py <unsigned.pdf> <signed.pdf>
       pdf_signature_check.py --verify <exported.pdf> <signed.pdf> [<trusted root> ...]

A permit set is signed by appending a PAdES signature as an incremental update
(permit WP-1.10). The first form signs <unsigned.pdf> that way with pyHanko into
<signed.pdf>, then checks it. The key and its certificate are made for this run
alone, so the check needs no signing card and holds no secret.

The second form checks a set signed outside Kecup, with a real KEP card in the
signer's own program: <signed.pdf> must begin with every byte of <exported.pdf>,
the set as Kecup wrote it, so the signing only appended; it must hold one
signature, intact, covering the whole file, with nothing changed after it. Trusted
root certificates (PEM or DER) make the check also require a trusted signer;
without them trust is reported as not checked. Then run veraPDF on <signed.pdf>
(`verapdf --flavour 2b <signed.pdf>`) to see it is still PDF/A-2b.

Exits 1 and prints why when the signature does not hold.
"""

import datetime
import logging
import sys

from asn1crypto import keys, pem, x509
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


def load_certificate(path):
    with open(path, "rb") as source:
        data = source.read()
    if pem.detect(data):
        _, _, data = pem.unarmor(data)
    return x509.Certificate.load(data)


def verify(exported, signed, trust_roots):
    """Prints what holds of the signature on <signed>; returns 0 when all of it does."""
    with open(exported, "rb") as source:
        export = source.read()
    with open(signed, "rb") as source:
        signed_bytes = source.read()
    if not signed_bytes.startswith(export):
        print(
            f"{signed}: does not begin with {exported}; the signing rewrote the export"
        )
        return 1
    print(
        f"export unchanged: {signed} begins with all {len(export)} bytes of {exported}"
    )
    if not trust_roots:
        # Without roots the signer cannot be trusted; pyHanko logs that at length.
        logging.getLogger("pyhanko").setLevel(logging.CRITICAL)
    with open(signed, "rb") as source:
        signatures = PdfFileReader(source).embedded_signatures
        if len(signatures) != 1:
            print(f"{signed}: {len(signatures)} signatures instead of 1")
            return 1
        status = validate_pdf_signature(
            signatures[0], ValidationContext(trust_roots=trust_roots or None)
        )
    holds = (
        status.intact
        and status.valid
        and (status.trusted or not trust_roots)
        and status.coverage == SignatureCoverageLevel.ENTIRE_FILE
        and status.modification_level == ModificationLevel.NONE
    )
    trusted = status.trusted if trust_roots else "not checked"
    print(
        f"intact={status.intact} valid={status.valid} trusted={trusted} "
        f"coverage={status.coverage.name} modifications={status.modification_level.name}"
    )
    return 0 if holds else 1


def sign(unsigned, signed):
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
    return verify(unsigned, signed, [cert])


if __name__ == "__main__":
    arguments = sys.argv[1:]
    if len(arguments) >= 3 and arguments[0] == "--verify":
        roots = [load_certificate(path) for path in arguments[3:]]
        sys.exit(verify(arguments[1], arguments[2], roots))
    if len(arguments) != 2:
        sys.exit(__doc__)
    sys.exit(sign(arguments[0], arguments[1]))
