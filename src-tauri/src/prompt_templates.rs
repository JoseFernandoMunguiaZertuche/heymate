use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PromptTemplate {
    pub name: String,
    pub description: String,
    pub template: String,
    pub category: String,
}

pub fn get_default_templates() -> Vec<PromptTemplate> {
    vec![
        PromptTemplate {
            name: "Auto Suggest".to_string(),
            description: "Automatically suggest the best paste based on context".to_string(),
            template: "Based on the following copy/screenshot context history, suggest the most intelligent paste content for the current situation:\n\n{context}\n\nProvide a smart paste suggestion that would be most useful right now. Focus on the most recent and relevant content.".to_string(),
            category: "automatic".to_string(),
        },
        PromptTemplate {
            name: "Format as Code".to_string(),
            description: "Format the content as code with proper syntax".to_string(),
            template: "Based on this context:\n{context}\n\nFormat the most relevant content as clean, properly formatted code. Detect the programming language and add appropriate syntax highlighting.".to_string(),
            category: "formatting".to_string(),
        },
        PromptTemplate {
            name: "Summarize Content".to_string(),
            description: "Create a concise summary of the copied content".to_string(),
            template: "Based on this context:\n{context}\n\nCreate a concise, well-structured summary of the most relevant content. Focus on key points and main ideas.".to_string(),
            category: "summarization".to_string(),
        },
        PromptTemplate {
            name: "Explain Concept".to_string(),
            description: "Provide a clear explanation of the copied content".to_string(),
            template: "Based on this context:\n{context}\n\nProvide a clear, educational explanation of the most relevant content. Break down complex concepts into easy-to-understand language.".to_string(),
            category: "explanation".to_string(),
        },
        PromptTemplate {
            name: "Create Email".to_string(),
            description: "Transform content into professional email format".to_string(),
            template: "Based on this context:\n{context}\n\nTransform the most relevant content into a professional email. Include appropriate subject line, greeting, body, and closing.".to_string(),
            category: "communication".to_string(),
        },
        PromptTemplate {
            name: "Generate Questions".to_string(),
            description: "Create thoughtful questions based on the content".to_string(),
            template: "Based on this context:\n{context}\n\nGenerate thoughtful, relevant questions that could be asked about the most relevant content. Include both basic and advanced questions.".to_string(),
            category: "analysis".to_string(),
        },
        PromptTemplate {
            name: "Create Action Items".to_string(),
            description: "Extract actionable tasks from the content".to_string(),
            template: "Based on this context:\n{context}\n\nExtract and create clear action items from the most relevant content. Format as a prioritized list with specific, actionable steps.".to_string(),
            category: "productivity".to_string(),
        },
        PromptTemplate {
            name: "Translate Content".to_string(),
            description: "Translate content to specified language".to_string(),
            template: "Based on this context:\n{context}\n\nTranslate the most relevant content to [TARGET_LANGUAGE]. Maintain the original meaning and tone while ensuring natural language flow.".to_string(),
            category: "language".to_string(),
        },
        PromptTemplate {
            name: "Extract Key Data".to_string(),
            description: "Extract structured data from the content".to_string(),
            template: "Based on this context:\n{context}\n\nExtract key data points from the most relevant content and present them in a structured format (JSON, table, or list as appropriate).".to_string(),
            category: "data".to_string(),
        },
        PromptTemplate {
            name: "Improve Writing".to_string(),
            description: "Enhance the writing quality and clarity".to_string(),
            template: "Based on this context:\n{context}\n\nImprove the writing quality of the most relevant content. Enhance clarity, fix grammar, improve flow, and make it more engaging while preserving the original meaning.".to_string(),
            category: "writing".to_string(),
        },
    ]
}

pub fn get_template_by_name(name: &str) -> Option<PromptTemplate> {
    get_default_templates().into_iter().find(|t| t.name == name)
}

pub fn get_templates_by_category(category: &str) -> Vec<PromptTemplate> {
    get_default_templates().into_iter().filter(|t| t.category == category).collect()
}

pub fn apply_template(template: &PromptTemplate, context: &str, custom_params: Option<&std::collections::HashMap<String, String>>) -> String {
    let mut result = template.template.replace("{context}", context);

    if let Some(params) = custom_params {
        for (key, value) in params {
            let placeholder = format!("[{}]", key.to_uppercase());
            result = result.replace(&placeholder, value);
        }
    }

    result
}