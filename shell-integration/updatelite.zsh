# updateLITE Arch Edition - zsh shell integration
# Source this file in ~/.zshrc

# Zsh completion for updatelite
_updatelite() {
    local -a opts
    opts=(
        '-n[Preview changes without applying]'
        '--dry-run[Preview changes without applying]'
        '--no-cleanup[Skip system cleanup phase]'
        '--no-services[Skip service status check]'
        '--retry-failed[Retry AUR packages held back after a failed build]'
        '--create-config[Create default config file]'
        '-v[Show version]'
        '--version[Show version]'
        '-h[Show help]'
        '--help[Show help]'
    )
    _describe 'options' opts
}

compdef _updatelite updatelite
