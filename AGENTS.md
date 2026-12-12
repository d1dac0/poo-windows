# Windows UI testing

- Never drive the real mouse, keyboard, clipboard or foreground window. Do not use desktop automation or capture the screen.
- Build with `cargo build --locked` and run `./dev/window-test.ps1`. Extend that harness for new UI tests.
- Start a new isolated Poo process hidden with focus disabled. Show only its verified HWND at the bottom without activation. Send input as messages to that HWND only. Use PrintWindow on the same HWND for pictures. Stop if identity or focus checks fail. Do not fall back to global input or screenshots.
- Use disposable fixtures for cleanup tests. Never test deletion on personal data.
