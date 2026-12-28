from unrender import Browser

with Browser() as browser:
    page = browser.open("https://example.com")
    print(page.markdown())
    print(page.metrics())
