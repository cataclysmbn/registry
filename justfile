# Trigger the registry-index Deploy site workflow, which builds and publishes the site
build-site ref="main":
    gh workflow run deploy.yml --repo cataclysmbn/registry-index --ref "{{ref}}"
