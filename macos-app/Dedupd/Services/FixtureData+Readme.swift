/// The model card every canned model has.
extension FixtureData {
    static let readme = """
    ---
    license: apache-2.0
    pipeline_tag: text-generation
    ---
    # SmolLM2 135M Instruct

    A small model for **on-device** use. This repository holds the GGUF files.

    ## How to use

    ```sh
    ollama run hf.co/bartowski/SmolLM2-135M-Instruct-GGUF:Q4_K_M
    ```

    The Q4_K_M file is a good first choice; Q8_0 is closest to the original.
    """
}
