import type { Home } from './home-types'

// The home page's words. Every statement was checked against the code;
// change one only after checking it again.
export const home: Home = {
  hero: {
    title: ['Download a model once.', 'Use it in Ollama, LM Studio and MLX.'],
    lead: 'Shared model storage for macOS. dedupd downloads a model from Hugging Face or ModelScope, stores it once and creates an APFS clone for every app.',
    // The apps on the dial's four arcs, clockwise from the upper left
    dial: ['LM Studio', 'MLX', 'llama.cpp', 'Ollama'],
    primary: 'Download for macOS',
    secondary: { label: 'Read the guide', href: '/guide/' },
    note: 'Free and open source. macOS 26 or later on Apple silicon.',
  },
  save: {
    heading: 'One 16 GB model, three apps, 16 GB on disk',
    paragraphs: [
      'Ollama, LM Studio and the Hugging Face cache each write a full copy of the weights. dedupd writes one copy to its store and creates an APFS clone in each app’s model folder. A clone uses the same disk blocks as the original.',
      'Models already on your Mac are hashed, and duplicate files are replaced with clones of identical content.',
    ],
    steps: [
      { heading: 'Search', text: 'Search Hugging Face or ModelScope in the app, or paste a model URL.' },
      { heading: 'Select apps', text: 'dedupd downloads the weights once and clones them into each selected app.' },
      { heading: 'Load', text: 'The model is listed in Ollama and LM Studio under its name on Hugging Face or ModelScope.' },
    ],
    example: {
      gb: 16,
      apps: ['Ollama', 'LM Studio', 'llama.cpp'],
      caption: 'A 16 GB GGUF model in three apps. One tick is 1 GB.',
    },
  },
  find: {
    heading: 'Models from Hugging Face and ModelScope',
    paragraphs: [
      'Select the site in the Source menu and search by name, format and task. A weights file that both sites publish has the same SHA-256 and is stored once. Models from ModelScope can also be activated in the ModelScope cache, which ModelScope’s own tools and mlx_lm read.',
      'The Library shows the GGUF and MLX editions of a model in one row. If one edition runs in all your apps for the model, dedupd names it and shows the disk space you free by deleting the others.',
    ],
    link: { label: 'What works with each site', href: '/compatibility/#model-sources' },
  },
  security: {
    heading: 'Safety checks before and after each download',
    paragraphs: [
      'dedupd inspects file types, GGUF and safetensors headers and chat templates before it downloads the weights. Executables, data hidden after the last tensor and templates with shell commands block the model.',
      'The stored files are inspected again before activation. With ClamAV set up, scripts, pickle files and archives are scanned for known malware. The checks do not detect backdoors trained into the weights.',
    ],
    checks: [
      { title: 'Inspect', text: 'File types, GGUF and safetensors headers, chat templates, Hugging Face scan results' },
      { title: 'Download', text: 'SHA-256 of every weights file' },
      { title: 'Scan', text: 'Second inspection of the stored files, and ClamAV if set up' },
      { title: 'Activate', text: 'Clones in the selected apps, unless a check blocked the model' },
    ],
    caption: 'A block can be overridden in the app with your login password.',
    link: { label: 'All safety checks', href: '/safety/' },
  },
  fit: {
    heading: 'Check GPU memory before you download',
    paragraphs: [
      'dedupd compares the size of the weights with the memory macOS allows the GPU to use. Up to 80% fits, up to 100% is tight, and more is too large. Both limits are configurable.',
      'Search results list the apps that can run each model. For GGUF models, dedupd recommends a quantization.',
    ],
    link: { label: 'Supported apps and formats', href: '/compatibility/' },
  },
  keep: {
    heading: 'Stored models work offline',
    paragraphs: [
      'The store keeps the weights, configuration, tokenizer and README of each model, also after the model is removed from Hugging Face or ModelScope. Activating a stored model in another app does not download the weights again.',
      'To free disk space, archive a model to an external disk. dedupd verifies the SHA-256 of the copy before it deletes the local files. It never deletes a model automatically.',
    ],
    link: { label: 'Archive a model', href: '/guide/#archive-to-another-disk' },
  },
}
