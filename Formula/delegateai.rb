class Delegateai < Formula
  desc "Control Claude Code and Codex on your Mac from Telegram"
  homepage "https://github.com/Ynn622/DeleGateAI"
  url "https://github.com/Ynn622/DeleGateAI/releases/download/v0.14.0/DeleGateAI-0.14.0-macos.tar.gz"
  sha256 "d38c4e851d7d921b4f513ed8cade5fa233cc522cc919f5b2c12c7da948e0fdde"
  license "MIT"

  depends_on macos: :ventura

  def install
    # Homebrew has already stepped into the only folder of the archive, the app.
    (prefix/"DeleGateAI.app").install Dir["*"]
    (bin/"delegateai").write <<~SH
      #!/bin/sh
      exec open "#{opt_prefix}/DeleGateAI.app"
    SH
  end

  def caveats
    <<~EOS
      Start it with:
        delegateai
      To start it with your Mac, tick 「登入時自動啟動」 in its menu.

      This build is not notarized by Apple. After an upgrade, quit and start it
      again. macOS may then ask once more for access to the keychain.
    EOS
  end

  test do
    system "codesign", "--verify", "--strict", prefix/"DeleGateAI.app"
  end
end
