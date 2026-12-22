import type { Home } from './home-types'

// The home page's words. Every statement was checked against the code;
// change one only after checking it again.
export const home: Home = {
  hero: {
    title: ['Download a model once.', 'Use it in Ollama, LM Studio and MLX.'],
    lead: 'dedupd is a macOS app and background service. It stores each Hugging Face model once and shares the files with your AI apps through APFS clones.',
    primary: 'Download for macOS',
    secondary: { label: 'Read the guide', href: '/guide/' },
    note: 'Free and open source. macOS 26 or later on Apple silicon.',
  },
  save: {
    heading: 'One 16 GB model, three apps, 16 GB on disk',
    paragraphs: [
      'Ollama, LM Studio and the Hugging Face cache each store their own copy of a model. dedupd stores the files once and creates an APFS clone in each app’s model folder. The clones share the same disk blocks.',
      'dedupd also scans the models already on your Mac and replaces duplicate files with clones.',
    ],
    steps: [
      { heading: 'Search', text: 'Search Hugging Face in the app, or paste a model link.' },
      { heading: 'Select apps', text: 'dedupd downloads the model once and adds it to each selected app.' },
      { heading: 'Run', text: 'The model is listed in Ollama and LM Studio, ready to load.' },
    ],
    example: {
      gb: 16,
      apps: ['Ollama', 'LM Studio', 'llama.cpp'],
      caption: 'Disk use of a 16 GB GGUF model in three apps. APFS is the standard file system on macOS.',
    },
  },
  security: {
    heading: 'Safety checks before and after each download',
    paragraphs: [
      'Pickle files, scripts and chat templates can run code on your Mac. dedupd inspects file names, GGUF and safetensors headers and chat templates, and reads Hugging Face’s own scan results. With ClamAV set up, it also scans for known malware.',
      'A serious finding, such as an executable or a shell command in a chat template, blocks the model from being added to any app. No findings does not prove that a model is safe.',
    ],
    checks: [
      { title: 'Before the download', text: 'File names, GGUF and safetensors headers, chat templates, Hugging Face scan results' },
      { title: 'Download', text: 'SHA-256 checksum of every weights file' },
      { title: 'After the download', text: 'Second check of the stored files, ClamAV scan if set up' },
      { title: 'Activation', text: 'The model is added to your apps if nothing serious was found' },
    ],
    caption: 'You can override a block in the app with your login password.',
    link: { label: 'Safety checks and their limits', href: '/safety/' },
  },
  fit: {
    heading: 'Check GPU memory before you download',
    paragraphs: [
      'Search results show whether a model fits in GPU memory, is tight or is too large, and which apps can run it. For GGUF models, dedupd recommends a quantization.',
      'A model fits when its weights use up to 80% of the memory macOS allows the GPU to use, and is tight up to 100%. You can change both limits. A long context needs more memory.',
    ],
    link: { label: 'Supported apps and formats', href: '/compatibility/' },
  },
  keep: {
    heading: 'Use downloaded models when Hugging Face is offline',
    paragraphs: [
      'Downloaded models stay on your Mac, also when they are removed from Hugging Face. You can add a stored model to another app without downloading it again.',
      'To free disk space, archive a model to an external disk and restore it later. dedupd never deletes a model automatically.',
    ],
    link: { label: 'Archive a model', href: '/guide/#archive-to-another-disk' },
  },
}
