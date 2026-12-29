class Butler < Formula
  desc "Version control for documents, spreadsheets and images"
  homepage "https://github.com/M-Kalanithi-14/butler"
  url "https://github.com/M-Kalanithi-14/butler/releases/download/vREPLACE_WITH_VERSION/butler-REPLACE_WITH_VERSION-linux-x64.tar.gz"
  version "REPLACE_WITH_VERSION"
  sha256 "REPLACE_WITH_SHA256"
  license any_of: ["MIT", "Apache-2.0"]

  depends_on arch: :x86_64
  depends_on :linux

  def install
    bin.install "butler-#{version}-linux-x64" => "butler"
    doc.install "Butler-THIRD-PARTY.txt"
  end

  test do
    assert_equal "butler #{version}", shell_output("#{bin}/butler --version").strip
  end
end
