//! LangExtract CLI - Privacy-preserving structured extraction for file organization.

mod aligner;
mod client;
mod config;
mod data;
mod parser;
mod preset;
mod prompt;
mod redactor;
mod rehydrator;
mod schema;
mod tokenizer;

use clap::{Parser, Subcommand};
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use crate::aligner::align_extractions;
use crate::client::OpenAIClient;
use crate::config::Config;
use crate::data::AnnotatedDocument;
use crate::parser::parse_response;
use crate::preset::RedactionPreset;
use crate::prompt::PromptBuilder;
use crate::redactor::redact_document;
use crate::rehydrator::{load_entity_map, rehydrate_document};
use crate::schema::{generate_schema_suggestion_prompt, ExtractionSchema};

#[derive(Parser, Debug)]
#[command(name = "langextract")]
#[command(about = "Privacy-preserving structured extraction for file organization")]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Extract structured data from files using a schema or examples
    Extract(ExtractArgs),

    /// Suggest a schema based on sample files and purpose
    SuggestSchema(SuggestSchemaArgs),

    /// List files with their extracted metadata (for organizing)
    Catalog(CatalogArgs),

    /// Redact sensitive entities from a document (privacy-preserving)
    Redact(RedactArgs),

    /// Rehydrate a document by replacing placeholders with original values
    Rehydrate(RehydrateArgs),
}

#[derive(Parser, Debug)]
struct ExtractArgs {
    /// Path to configuration file (for API settings)
    #[arg(short, long)]
    config: PathBuf,

    /// Path to schema file (YAML) - alternative to config examples
    #[arg(short, long)]
    schema: Option<PathBuf>,

    /// Input file (reads from stdin if not provided)
    #[arg(short, long)]
    input: Option<PathBuf>,

    /// Process all files in a folder
    #[arg(short, long)]
    folder: Option<PathBuf>,

    /// File extensions to process (e.g., "txt,md,pdf")
    #[arg(long, default_value = "txt,md")]
    extensions: String,

    /// Output file (writes to stdout if not provided)
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Exclude source text from output (privacy mode)
    #[arg(long)]
    no_text: bool,
}

#[derive(Parser, Debug)]
struct SuggestSchemaArgs {
    /// Path to configuration file (for API settings)
    #[arg(short, long)]
    config: PathBuf,

    /// Folder to analyze for schema suggestion
    #[arg(short, long)]
    folder: PathBuf,

    /// Purpose of the schema (e.g., "organize by project", "categorize invoices")
    #[arg(short, long)]
    purpose: String,

    /// Output file for suggested schema (writes to stdout if not provided)
    #[arg(short, long)]
    output: Option<PathBuf>,
}

#[derive(Parser, Debug)]
struct CatalogArgs {
    /// Path to configuration file
    #[arg(short, long)]
    config: PathBuf,

    /// Path to schema file
    #[arg(short, long)]
    schema: PathBuf,

    /// Folder containing files to catalog
    #[arg(short, long)]
    folder: PathBuf,

    /// File extensions to process
    #[arg(long, default_value = "txt,md")]
    extensions: String,

    /// Output file (JSONL catalog)
    #[arg(short, long)]
    output: Option<PathBuf>,
}

#[derive(Parser, Debug)]
struct RedactArgs {
    /// Path to configuration file (for API settings)
    #[arg(short, long)]
    config: PathBuf,

    /// Input file to redact (reads from stdin if not provided)
    #[arg(short, long)]
    input: Option<PathBuf>,

    /// Output file for redacted document (writes to stdout if not provided)
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Built-in preset to use (e.g., "legal", "medical")
    #[arg(long)]
    preset: Option<String>,

    /// Custom preset file (YAML)
    #[arg(long)]
    preset_file: Option<PathBuf>,

    /// Output file for entity map (required)
    #[arg(long)]
    map: PathBuf,
}

#[derive(Parser, Debug)]
struct RehydrateArgs {
    /// Entity map file from redaction
    #[arg(long)]
    map: PathBuf,

    /// Input file to rehydrate (reads from stdin if not provided)
    #[arg(short, long)]
    input: Option<PathBuf>,

    /// Output file (writes to stdout if not provided)
    #[arg(short, long)]
    output: Option<PathBuf>,
}

/// File metadata output for catalog/organizing
#[derive(Debug, Serialize, Deserialize)]
struct FileMetadata {
    /// Relative path to the file
    path: String,
    /// Filename only
    filename: String,
    /// Extracted fields (schema-based)
    metadata: serde_json::Value,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Extract(args) => run_extract(args).await,
        Commands::SuggestSchema(args) => run_suggest_schema(args).await,
        Commands::Catalog(args) => run_catalog(args).await,
        Commands::Redact(args) => run_redact(args).await,
        Commands::Rehydrate(args) => run_rehydrate(args).await,
    }
}

/// Run the extract command
async fn run_extract(args: ExtractArgs) -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_file(&args.config)?;
    let client = build_client(&config);

    // Determine prompt source: schema or config examples
    let prompt_builder = if let Some(schema_path) = &args.schema {
        let schema = ExtractionSchema::from_file(schema_path)?;
        PromptBuilder::new(schema.to_prompt_description()).with_examples(vec![])
    } else {
        PromptBuilder::new(config.prompt_description.clone()).with_examples(config.examples.clone())
    };

    let include_text = !args.no_text;

    // Process folder or single file
    let results = if let Some(folder) = &args.folder {
        process_folder(folder, &args.extensions, &prompt_builder, &client, include_text).await?
    } else {
        let input_text = read_input(&args.input)?;
        let doc = process_single(&input_text, &prompt_builder, &client, include_text).await?;
        vec![doc]
    };

    write_output(&args.output, &results)?;
    Ok(())
}

/// Run the suggest-schema command
async fn run_suggest_schema(args: SuggestSchemaArgs) -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_file(&args.config)?;
    let client = build_client(&config);

    // List files in folder
    let filenames: Vec<String> = fs::read_dir(&args.folder)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();

    let prompt = generate_schema_suggestion_prompt(&args.purpose, &filenames);
    let response = client.complete(&prompt).await?;

    // Write response (should be YAML schema)
    let output: Box<dyn Write> = match &args.output {
        Some(p) => Box::new(fs::File::create(p)?),
        None => Box::new(io::stdout()),
    };
    let mut writer = io::BufWriter::new(output);
    writeln!(writer, "{}", response)?;

    Ok(())
}

/// Run the catalog command - creates a metadata catalog for organizing
async fn run_catalog(args: CatalogArgs) -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_file(&args.config)?;
    let client = build_client(&config);
    let schema = ExtractionSchema::from_file(&args.schema)?;

    let prompt_builder = PromptBuilder::new(schema.to_prompt_description()).with_examples(vec![]);

    let extensions: Vec<&str> = args.extensions.split(',').map(|s| s.trim()).collect();

    let output: Box<dyn Write> = match &args.output {
        Some(p) => Box::new(fs::File::create(p)?),
        None => Box::new(io::stdout()),
    };
    let mut writer = io::BufWriter::new(output);

    // Process each file and output metadata
    for entry in fs::read_dir(&args.folder)? {
        let entry = entry?;
        let path = entry.path();

        if !path.is_file() {
            continue;
        }

        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !extensions.contains(&ext) {
            continue;
        }

        let content = match fs::read_to_string(&path) {
            Ok(c) => c,
            Err(_) => continue, // Skip unreadable files
        };

        let prompt = prompt_builder.build(&content);
        let response = match client.complete(&prompt).await {
            Ok(r) => r,
            Err(e) => {
                eprintln!("Error processing {:?}: {}", path, e);
                continue;
            }
        };

        // Parse response as raw JSON (schema-based, not extraction format)
        let metadata: serde_json::Value = extract_json_from_response(&response)?;

        let file_meta = FileMetadata {
            path: path.strip_prefix(&args.folder)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string(),
            filename: path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            metadata,
        };

        serde_json::to_writer(&mut writer, &file_meta)?;
        writeln!(writer)?;
    }

    Ok(())
}

/// Run the redact command - extract entities and produce anonymized document
async fn run_redact(args: RedactArgs) -> Result<(), Box<dyn std::error::Error>> {
    let config = Config::from_file(&args.config)?;
    let client = build_client(&config);

    // Load preset
    let preset = if let Some(preset_name) = &args.preset {
        RedactionPreset::builtin(preset_name)?
    } else if let Some(preset_file) = &args.preset_file {
        RedactionPreset::from_file(preset_file)?
    } else {
        // Default to legal preset
        eprintln!("No preset specified, using 'legal' preset");
        RedactionPreset::builtin("legal")?
    };

    // Read input
    let input_text = read_input(&args.input)?;

    eprintln!("Extracting entities using {} preset...", preset.name);

    // Perform redaction
    let result = redact_document(&input_text, &preset, &client).await?;

    eprintln!(
        "Redacted {} entities ({} total occurrences)",
        result.entity_map.stats.total_entities,
        result.entity_map.stats.total_redactions
    );

    // Write entity map
    let map_json = serde_json::to_string_pretty(&result.entity_map)?;
    fs::write(&args.map, map_json)?;
    eprintln!("Entity map saved to: {:?}", args.map);

    // Write redacted document
    let output: Box<dyn Write> = match &args.output {
        Some(p) => Box::new(fs::File::create(p)?),
        None => Box::new(io::stdout()),
    };
    let mut writer = io::BufWriter::new(output);
    write!(writer, "{}", result.redacted_text)?;

    Ok(())
}

/// Run the rehydrate command - replace placeholders with original values
async fn run_rehydrate(args: RehydrateArgs) -> Result<(), Box<dyn std::error::Error>> {
    // Load entity map
    let entity_map = load_entity_map(&args.map)?;

    // Read input
    let input_text = read_input(&args.input)?;

    // Perform rehydration
    let rehydrated = rehydrate_document(&input_text, &entity_map);

    // Write output
    let output: Box<dyn Write> = match &args.output {
        Some(p) => Box::new(fs::File::create(p)?),
        None => Box::new(io::stdout()),
    };
    let mut writer = io::BufWriter::new(output);
    write!(writer, "{}", rehydrated)?;

    Ok(())
}

/// Build OpenAI client from config
fn build_client(config: &Config) -> OpenAIClient {
    let mut client = OpenAIClient::new(config.api_key.clone(), config.model.clone());
    if let Some(base_url) = &config.base_url {
        client = client.with_base_url(base_url.clone());
    }
    if let Some(temp) = config.temperature {
        client = client.with_temperature(temp);
    }
    client
}

/// Read input from file or stdin
fn read_input(path: &Option<PathBuf>) -> Result<String, io::Error> {
    match path {
        Some(p) => fs::read_to_string(p),
        None => {
            let mut buffer = String::new();
            io::stdin().read_to_string(&mut buffer)?;
            Ok(buffer)
        }
    }
}

/// Write annotated documents to output
fn write_output(
    path: &Option<PathBuf>,
    results: &[AnnotatedDocument],
) -> Result<(), Box<dyn std::error::Error>> {
    let output: Box<dyn Write> = match path {
        Some(p) => Box::new(fs::File::create(p)?),
        None => Box::new(io::stdout()),
    };

    let mut writer = io::BufWriter::new(output);

    if results.len() > 1 {
        // JSONL format for multiple documents
        for doc in results {
            serde_json::to_writer(&mut writer, doc)?;
            writeln!(writer)?;
        }
    } else if let Some(doc) = results.first() {
        serde_json::to_writer_pretty(&mut writer, doc)?;
        writeln!(writer)?;
    }

    Ok(())
}

/// Process a folder of files
async fn process_folder(
    folder: &PathBuf,
    extensions: &str,
    prompt_builder: &PromptBuilder,
    client: &OpenAIClient,
    include_text: bool,
) -> Result<Vec<AnnotatedDocument>, Box<dyn std::error::Error>> {
    let extensions: Vec<&str> = extensions.split(',').map(|s| s.trim()).collect();
    let mut results = Vec::new();

    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();

        if !path.is_file() {
            continue;
        }

        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !extensions.contains(&ext) {
            continue;
        }

        let content = match fs::read_to_string(&path) {
            Ok(c) => c,
            Err(_) => continue,
        };

        match process_single(&content, prompt_builder, client, include_text).await {
            Ok(doc) => {
                // Use filename as document_id
                let doc = doc.with_id(
                    path.file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_else(|| "unknown".to_string()),
                );
                results.push(doc);
            }
            Err(e) => {
                eprintln!("Error processing {:?}: {}", path, e);
            }
        }
    }

    Ok(results)
}

/// Process a single document
async fn process_single(
    text: &str,
    prompt_builder: &PromptBuilder,
    client: &OpenAIClient,
    include_text: bool,
) -> Result<AnnotatedDocument, Box<dyn std::error::Error>> {
    let prompt = prompt_builder.build(text);
    let response = client.complete(&prompt).await?;
    let mut extractions = parse_response(&response)?;

    align_extractions(text, &mut extractions);

    let doc = AnnotatedDocument::new(
        if include_text { Some(text.to_string()) } else { None },
        extractions,
    );

    Ok(doc)
}

/// Extract JSON object from LLM response (handles fences)
fn extract_json_from_response(response: &str) -> Result<serde_json::Value, Box<dyn std::error::Error>> {
    // Try to find JSON in code fences
    let fence_re = regex::Regex::new(r"```(?:json|JSON)?\s*\n?([\s\S]*?)```")?;

    let content = if let Some(captures) = fence_re.captures(response) {
        captures.get(1).map(|m| m.as_str()).unwrap_or(response)
    } else {
        response.trim()
    };

    // Parse JSON, looking for extractions wrapper or raw object
    let value: serde_json::Value = serde_json::from_str(content)?;

    // If wrapped in "extractions", unwrap it
    if let Some(extractions) = value.get("extractions") {
        if let Some(first) = extractions.as_array().and_then(|a| a.first()) {
            return Ok(first.clone());
        }
    }

    Ok(value)
}
