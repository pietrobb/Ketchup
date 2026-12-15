"""Sign a PDF the way a qualified electronic signature (KEP) is added, and check it.

Usage: pdf_signature_check.py <unsigned.pdf> <signed.pdf>
       pdf_signature_check.py --long-term <unsigned.pdf> <signed.pdf>
       pdf_signature_check.py --verify <exported.pdf> <signed.pdf> [<trusted root> ...]

A permit set is signed by appending a PAdES signature as an incremental update
(permit WP-1.10). The first form signs <unsigned.pdf> that way with pyHanko into
<signed.pdf>, then checks it. The key and its certificate are made for this run
alone, so the check needs no signing card and holds no secret. With --long-term
it then appends what a long-term (PAdES-B-LTA) signer adds after the signature:
validation data and a document timestamp, from a timestamp authority made for
this run.

The --verify form checks a set signed outside Kecup, with a real KEP card in the
signer's own program: <signed.pdf> must begin with every byte of <exported.pdf>,
the set as Kecup wrote it, so the signing only appended; it must hold one
signature, intact, and end with its last revision. After the signature only
validation data and document timestamps may follow, each timestamp intact; any
other change fails. Trusted root certificates (PEM or DER) make the check also
require a trusted signer; without them trust is reported as not checked. Then run
veraPDF on <signed.pdf> (`verapdf --flavour 2b <signed.pdf>`) to see it is still
PDF/A-2b.

Exits 1 and prints why when the signature does not hold.
"""

import datetime
import logging
import re
import sys
from io import BytesIO

from asn1crypto import keys, pem, x509
from cryptography import x509 as cx509
from cryptography.hazmat.primitives import hashes, serialization
from cryptography.hazmat.primitives.asymmetric import rsa
from cryptography.x509.oid import ExtendedKeyUsageOID, NameOID
from pyhanko.pdf_utils.incremental_writer import IncrementalPdfFileWriter
from pyhanko.pdf_utils.reader import PdfFileReader
from pyhanko.sign import fields, signers
from pyhanko.sign.diff_analysis import ModificationLevel
from pyhanko.sign.timestamps.dummy_client import DummyTimeStamper
from pyhanko.sign.validation import validate_pdf_signature, validate_pdf_timestamp
from pyhanko.sign.validation.dss import DocumentSecurityStore
from pyhanko.sign.validation.status import SignatureCoverageLevel
from pyhanko_certvalidator import ValidationContext
from pyhanko_certvalidator.registry import SimpleCertificateStore


def signing_identity(timestamping=False):
    """A fresh RSA key and a self-signed certificate allowed to sign documents, or
    with `timestamping` to sign timestamps."""
    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    common_name = "Ketchup TSA test" if timestamping else "Ketchup KEP test"
    name = cx509.Name([cx509.NameAttribute(NameOID.COMMON_NAME, common_name)])
    now = datetime.datetime.now(datetime.timezone.utc)
    builder = (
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
                content_commitment=not timestamping,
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
    )
    if timestamping:
        builder = builder.add_extension(
            cx509.ExtendedKeyUsage([ExtendedKeyUsageOID.TIME_STAMPING]), critical=True
        )
    certificate = builder.sign(key, hashes.SHA256())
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
    # Without roots the signer cannot be trusted, and a timestamp authority is not
    # checked for trust either; pyHanko logs that at length.
    logging.getLogger("pyhanko").setLevel(logging.CRITICAL)
    with open(signed, "rb") as source:
        reader = PdfFileReader(source)
        embedded = reader.embedded_signatures
        signatures = [s for s in embedded if s.sig_object_type != "/DocTimeStamp"]
        if len(signatures) != 1:
            print(f"{signed}: {len(signatures)} signatures instead of 1")
            return 1
        # A file that does not end with its last revision had bytes appended that
        # no revision holds, so nothing checks them.
        last = reader.xrefs.get_xref_container_info(reader.xrefs.total_revisions - 1)
        ending = re.search(rb"startxref\s+(\d+)\s+%%EOF\s*\Z", signed_bytes)
        if ending is None or int(ending.group(1)) != last.declared_startxref:
            print(f"{signed}: bytes follow its last revision")
            return 1
        context = ValidationContext(trust_roots=trust_roots or None)
        holds = True
        for item in embedded:
            # Long-term signing (PAdES-B-LT/B-LTA) appends validation data and
            # document timestamps after the signature: an earlier signature or
            # timestamp then covers its own revision, and pyHanko rates what follows
            # LTA_UPDATES. Form filling, annotations or any other change still fail.
            if item.sig_object_type == "/DocTimeStamp":
                kind = "document timestamp"
                status = validate_pdf_timestamp(item, ValidationContext())
                trusted = "not checked"
                trust_holds = True
            else:
                kind = "signature"
                status = validate_pdf_signature(item, context)
                trusted = status.trusted if trust_roots else "not checked"
                trust_holds = status.trusted or not trust_roots
            holds = holds and (
                status.intact
                and status.valid
                and trust_holds
                and status.coverage
                in (
                    SignatureCoverageLevel.ENTIRE_FILE,
                    SignatureCoverageLevel.ENTIRE_REVISION,
                )
                and status.modification_level
                in (ModificationLevel.NONE, ModificationLevel.LTA_UPDATES)
            )
            print(
                f"{kind}: intact={status.intact} valid={status.valid} trusted={trusted} "
                f"coverage={status.coverage.name} "
                f"modifications={status.modification_level.name}"
            )
    return 0 if holds else 1


def add_long_term_data(signed, cert):
    """Appends what a PAdES-B-LTA signer adds after the signature: validation data
    (a DSS) and a document timestamp from a timestamp authority made for this run."""
    with open(signed, "r+b") as target:
        DocumentSecurityStore.add_dss(target, sig_contents=None, certs=[cert])
    tsa_cert, tsa_key = signing_identity(timestamping=True)
    stamper = signers.PdfTimeStamper(
        DummyTimeStamper(tsa_cert=tsa_cert, tsa_key=tsa_key)
    )
    with open(signed, "rb") as source:
        writer = IncrementalPdfFileWriter(BytesIO(source.read()))
    with open(signed, "wb") as target:
        stamper.timestamp_pdf(writer, "sha256", output=target)


def sign(unsigned, signed, long_term=False):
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
    if long_term:
        add_long_term_data(signed, cert)
    return verify(unsigned, signed, [cert])


if __name__ == "__main__":
    arguments = sys.argv[1:]
    if len(arguments) >= 3 and arguments[0] == "--verify":
        roots = [load_certificate(path) for path in arguments[3:]]
        sys.exit(verify(arguments[1], arguments[2], roots))
    if len(arguments) == 3 and arguments[0] == "--long-term":
        sys.exit(sign(arguments[1], arguments[2], long_term=True))
    if len(arguments) != 2:
        sys.exit(__doc__)
    sys.exit(sign(arguments[0], arguments[1]))
