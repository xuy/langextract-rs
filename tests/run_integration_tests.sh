#!/bin/bash
# Integration tests for langextract using local llama.cpp server

set -e

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"
BINARY="$PROJECT_DIR/target/release/langextract"
TESTS_DIR="$SCRIPT_DIR"

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

echo "========================================"
echo "LangExtract Integration Tests"
echo "========================================"
echo ""

# Check if binary exists
if [ ! -f "$BINARY" ]; then
    echo -e "${RED}Error: Binary not found at $BINARY${NC}"
    echo "Run 'cargo build --release' first"
    exit 1
fi

# Check if server is running
if ! curl -s http://localhost:8080/v1/models > /dev/null 2>&1; then
    echo -e "${RED}Error: Local LLM server not running at localhost:8080${NC}"
    exit 1
fi

echo -e "${GREEN}✓ Binary found${NC}"
echo -e "${GREEN}✓ Local LLM server is running${NC}"
echo ""

# Test counter
PASSED=0
FAILED=0

run_test() {
    local test_name="$1"
    local cmd="$2"
    local expected_check="$3"

    echo -e "${YELLOW}Test: $test_name${NC}"
    echo "Command: $cmd"

    # Run the command and capture output
    set +e
    output=$(eval "$cmd" 2>&1)
    exit_code=$?
    set -e

    if [ $exit_code -ne 0 ]; then
        echo -e "${RED}✗ FAILED (exit code: $exit_code)${NC}"
        echo "Output: $output"
        ((FAILED++))
        echo ""
        return
    fi

    # Check expected content if provided
    if [ -n "$expected_check" ]; then
        if echo "$output" | grep -q "$expected_check"; then
            echo -e "${GREEN}✓ PASSED${NC}"
            ((PASSED++))
        else
            echo -e "${RED}✗ FAILED (expected '$expected_check' not found)${NC}"
            echo "Output: $output"
            ((FAILED++))
        fi
    else
        echo -e "${GREEN}✓ PASSED${NC}"
        ((PASSED++))
    fi

    echo ""
}

# ============================================
# TEST 1: Basic extraction with examples
# ============================================
run_test "Basic extraction - single file" \
    "$BINARY extract -c $TESTS_DIR/local-config.yaml -i $TESTS_DIR/input1.txt" \
    "extraction"

# ============================================
# TEST 2: Extraction with --no-text flag
# ============================================
echo -e "${YELLOW}Test: Extraction with --no-text (privacy mode)${NC}"
output=$($BINARY extract -c $TESTS_DIR/local-config.yaml -i $TESTS_DIR/input1.txt --no-text 2>&1)
if echo "$output" | grep -q '"text":'; then
    echo -e "${RED}✗ FAILED (text field should not be present)${NC}"
    ((FAILED++))
else
    echo -e "${GREEN}✓ PASSED (text field correctly omitted)${NC}"
    ((PASSED++))
fi
echo ""

# ============================================
# TEST 3: Schema-based extraction
# ============================================
run_test "Schema-based extraction" \
    "$BINARY extract -c $TESTS_DIR/local-config.yaml -s $TESTS_DIR/test-schema.yaml -i $TESTS_DIR/input2.txt" \
    "extraction"

# ============================================
# TEST 4: Folder processing
# ============================================
run_test "Folder processing" \
    "$BINARY extract -c $TESTS_DIR/local-config.yaml -f $TESTS_DIR --extensions txt -o /dev/stdout" \
    "document_id"

# ============================================
# TEST 5: Catalog command
# ============================================
run_test "Catalog command" \
    "$BINARY catalog -c $TESTS_DIR/local-config.yaml -s $TESTS_DIR/test-schema.yaml -f $TESTS_DIR --extensions txt" \
    "filename"

# ============================================
# TEST 6: Entity alignment check
# ============================================
echo -e "${YELLOW}Test: Entity alignment (char_interval)${NC}"
output=$($BINARY extract -c $TESTS_DIR/local-config.yaml -i $TESTS_DIR/input1.txt 2>&1)
if echo "$output" | grep -q '"char_interval"'; then
    echo -e "${GREEN}✓ PASSED (char_interval present)${NC}"
    ((PASSED++))
else
    echo -e "${RED}✗ FAILED (char_interval not found)${NC}"
    ((FAILED++))
fi
echo ""

# ============================================
# TEST 7: Help command
# ============================================
run_test "Help command works" \
    "$BINARY --help" \
    "Privacy-preserving"

# ============================================
# Summary
# ============================================
echo "========================================"
echo "Test Summary"
echo "========================================"
echo -e "Passed: ${GREEN}$PASSED${NC}"
echo -e "Failed: ${RED}$FAILED${NC}"
echo ""

if [ $FAILED -eq 0 ]; then
    echo -e "${GREEN}All tests passed!${NC}"
    exit 0
else
    echo -e "${RED}Some tests failed.${NC}"
    exit 1
fi
