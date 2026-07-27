# Reference Project Notes

## nvbn/thefuck

Source: https://github.com/nvbn/thefuck

- Core job: correct the previously failed console command.
- Uses deterministic rules to match a command/output pair and generate one or more corrected commands.
- Presents candidates interactively and supports explicit confirmation by default.
- Supports shell aliases/integration across several shells.
- Useful lesson: local rules are fast, explainable, and reliable for common failures, while shell history/output capture is part of the product rather than an implementation detail.

## faithleysath/fuckit.sh

Source: https://github.com/faithleysath/fuckit.sh

- Core job: convert a natural-language request into a Shell command using an LLM.
- Sends relevant system context such as operating system and package manager to improve generation.
- Shows the command and asks for confirmation before execution.
- Supports macOS and common Linux distributions, with Chinese and English experiences.
- Useful lesson: LLM generation broadens coverage, but requires explicit context minimization, output parsing, credential configuration, and local safety enforcement.

## Synthesis for This Product

- Unify two user intents behind one CLI:
  1. repair a failed command;
  2. generate a command from natural language.
- Prefer a layered approach during design research:
  1. collect minimal local context;
  2. optionally apply deterministic local corrections;
  3. call the configured model when needed;
  4. parse into a strict command-candidate contract;
  5. run local risk checks;
  6. preview, explain, and require the appropriate confirmation.
- Do not decide the implementation language, model provider, shell support matrix, or execution policy until product choices and technical research converge.
