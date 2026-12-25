"""Package a local release executable with its checksum and installer."""

import argparse
import tarfile
from hashlib import sha256
from io import BytesIO
from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile


def create_archive(binary: Path, target: str, output: Path) -> Path:
    directory = Path(__file__).resolve().parent
    license_file = directory.parents[2] / "LICENSE"
    # The executable contains the skills these notices belong to.
    notice_file = directory.parents[2] / "registry" / "NOTICE"
    windows = target.startswith("windows-")
    suffix = "zip" if windows else "tar.gz"
    archive = output / f"adk-{target}.{suffix}"
    executable = binary.read_bytes()
    digest = sha256(executable).hexdigest()
    output.mkdir(parents=True, exist_ok=True)

    if windows:
        with ZipFile(archive, "x", compression=ZIP_DEFLATED) as package:
            package.writestr("adk.exe", executable)
            package.write(directory / "install.ps1", "install.ps1")
            package.write(license_file, "LICENSE")
            package.write(notice_file, "NOTICE")
            package.write(directory.parent / "README.md", "README.md")
            package.writestr("adk.sha256", f"{digest}\n")
    else:
        with tarfile.open(archive, "x:gz") as package:
            binary_record = tarfile.TarInfo("adk")
            binary_record.size = len(executable)
            binary_record.mode = 0o755
            package.addfile(binary_record, BytesIO(executable))
            package.add(directory / "install.sh", arcname="install.sh")
            package.add(license_file, arcname="LICENSE")
            package.add(notice_file, arcname="NOTICE")
            package.add(directory.parent / "README.md", arcname="README.md")
            checksum = f"{digest}\n".encode("ascii")
            record = tarfile.TarInfo("adk.sha256")
            record.size = len(checksum)
            record.mode = 0o644
            package.addfile(record, BytesIO(checksum))

    checksum_file = archive.with_name(f"{archive.name}.sha256")
    checksum_file.write_text(f"{sha256(archive.read_bytes()).hexdigest()}\n", encoding="ascii")
    return archive


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=Path)
    parser.add_argument(
        "--target",
        required=True,
        choices=[
            "windows-x64",
            "windows-arm64",
            "linux-x64",
            "linux-arm64",
            "macos-x64",
            "macos-arm64",
        ],
    )
    parser.add_argument("--out", required=True, type=Path)
    args = parser.parse_args()
    print(create_archive(args.binary, args.target, args.out))


if __name__ == "__main__":
    main()
