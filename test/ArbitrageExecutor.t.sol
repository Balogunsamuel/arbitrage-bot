// SPDX-License-Identifier: MIT
pragma solidity ^0.8.20;

import "forge-std/Test.sol";
import "../contracts/ArbitrageExecutor.sol";
import "@openzeppelin/contracts/token/ERC20/ERC20.sol";

// Mock ERC20 token for testing
contract MockERC20 is ERC20 {
    constructor(string memory name, string memory symbol) ERC20(name, symbol) {
        _mint(msg.sender, 1000000 * 10**18);
    }

    function mint(address to, uint256 amount) external {
        _mint(to, amount);
    }
}

// Mock Uniswap V2 Router for testing
contract MockUniswapRouter {
    mapping(address => mapping(address => uint256)) public prices;

    function setPrice(address tokenA, address tokenB, uint256 price) external {
        prices[tokenA][tokenB] = price;
    }

    function swapExactTokensForTokens(
        uint256 amountIn,
        uint256 amountOutMin,
        address[] calldata path,
        address to,
        uint256 deadline
    ) external returns (uint256[] memory amounts) {
        require(path.length == 2, "Invalid path");
        require(deadline >= block.timestamp, "Expired");

        address tokenIn = path[0];
        address tokenOut = path[1];

        uint256 price = prices[tokenIn][tokenOut];
        require(price > 0, "Price not set");

        uint256 amountOut = (amountIn * price) / 1e18;
        require(amountOut >= amountOutMin, "Insufficient output");

        // Transfer tokens
        ERC20(tokenIn).transferFrom(msg.sender, address(this), amountIn);
        MockERC20(tokenOut).mint(to, amountOut);

        amounts = new uint256[](2);
        amounts[0] = amountIn;
        amounts[1] = amountOut;
    }

    function getAmountsOut(uint256 amountIn, address[] calldata path)
        external
        view
        returns (uint256[] memory amounts)
    {
        require(path.length == 2, "Invalid path");

        address tokenIn = path[0];
        address tokenOut = path[1];

        uint256 price = prices[tokenIn][tokenOut];
        uint256 amountOut = (amountIn * price) / 1e18;

        amounts = new uint256[](2);
        amounts[0] = amountIn;
        amounts[1] = amountOut;
    }
}

contract ArbitrageExecutorTest is Test {
    ArbitrageExecutor public executor;
    MockERC20 public tokenA;
    MockERC20 public tokenB;
    MockUniswapRouter public router1;
    MockUniswapRouter public router2;

    address public owner;
    address public profitRecipient;
    address public user;

    function setUp() public {
        owner = address(this);
        profitRecipient = address(0x1234);
        user = address(0x5678);

        // Deploy contracts
        executor = new ArbitrageExecutor(profitRecipient);
        tokenA = new MockERC20("Token A", "TKNA");
        tokenB = new MockERC20("Token B", "TKNB");
        router1 = new MockUniswapRouter();
        router2 = new MockUniswapRouter();

        // Approve routers
        executor.approveRouter(address(router1));
        executor.approveRouter(address(router2));

        // Setup prices for profitable arbitrage
        // DEX1: 1 TKNA = 1.05 TKNB
        router1.setPrice(address(tokenA), address(tokenB), 1.05e18);

        // DEX2: 1 TKNB = 1.00 TKNA
        router2.setPrice(address(tokenB), address(tokenA), 1.00e18);

        // This creates a profitable arbitrage:
        // 100 TKNA -> 105 TKNB -> 105 TKNA = 5 TKNA profit

        // Mint tokens to user
        tokenA.mint(user, 1000e18);
        tokenB.mint(user, 1000e18);

        // Mint tokens to routers for swaps
        tokenA.mint(address(router1), 10000e18);
        tokenA.mint(address(router2), 10000e18);
        tokenB.mint(address(router1), 10000e18);
        tokenB.mint(address(router2), 10000e18);
    }

    function testExecuteArbitrage() public {
        uint256 amountIn = 100e18;
        uint256 minAmountOut = 100e18;

        // Transfer tokens to user and approve
        vm.startPrank(user);
        tokenA.approve(address(executor), amountIn);

        // Prepare parameters
        address[] memory tokens = new address[](3);
        tokens[0] = address(tokenA);
        tokens[1] = address(tokenB);
        tokens[2] = address(tokenA);

        address[] memory routers = new address[](2);
        routers[0] = address(router1);
        routers[1] = address(router2);

        vm.stopPrank();

        // Execute as owner
        vm.prank(owner);
        vm.startPrank(user);
        tokenA.approve(address(executor), amountIn);
        vm.stopPrank();

        // Execute arbitrage
        vm.prank(owner);
        uint256 profit = executor.executeArbitrage(tokens, routers, amountIn, minAmountOut);

        // Check profit
        assertGt(profit, 0, "Should have profit");
        assertEq(profit, 5e18, "Profit should be 5 TKNA");

        // Check profit recipient balance
        assertEq(tokenA.balanceOf(profitRecipient), profit, "Profit recipient should receive profit");
    }

    function testSimulateArbitrage() public {
        uint256 amountIn = 100e18;

        address[] memory tokens = new address[](3);
        tokens[0] = address(tokenA);
        tokens[1] = address(tokenB);
        tokens[2] = address(tokenA);

        address[] memory routers = new address[](2);
        routers[0] = address(router1);
        routers[1] = address(router2);

        uint256 expectedOut = executor.simulateArbitrage(tokens, routers, amountIn);

        assertEq(expectedOut, 105e18, "Expected output should be 105 TKNA");
    }

    function testOnlyOwnerCanExecute() public {
        uint256 amountIn = 100e18;

        address[] memory tokens = new address[](3);
        tokens[0] = address(tokenA);
        tokens[1] = address(tokenB);
        tokens[2] = address(tokenA);

        address[] memory routers = new address[](2);
        routers[0] = address(router1);
        routers[1] = address(router2);

        vm.prank(user);
        vm.expectRevert();
        executor.executeArbitrage(tokens, routers, amountIn, amountIn);
    }

    function testEmergencyWithdraw() public {
        // Send some tokens to executor
        tokenA.transfer(address(executor), 100e18);

        uint256 balanceBefore = tokenA.balanceOf(owner);

        // Emergency withdraw
        executor.emergencyWithdraw(address(tokenA), 100e18);

        uint256 balanceAfter = tokenA.balanceOf(owner);

        assertEq(balanceAfter - balanceBefore, 100e18, "Should withdraw tokens");
    }

    function testSetProfitRecipient() public {
        address newRecipient = address(0x9999);
        executor.setProfitRecipient(newRecipient);

        assertEq(executor.profitRecipient(), newRecipient, "Profit recipient should be updated");
    }

    function testApproveRevokeRouter() public {
        address newRouter = address(0x8888);

        executor.approveRouter(newRouter);
        assertTrue(executor.approvedRouters(newRouter), "Router should be approved");

        executor.revokeRouter(newRouter);
        assertFalse(executor.approvedRouters(newRouter), "Router should be revoked");
    }

    function testFailUnprofitableArbitrage() public {
        // Setup unprofitable scenario
        // DEX1: 1 TKNA = 0.95 TKNB (worse rate)
        router1.setPrice(address(tokenA), address(tokenB), 0.95e18);

        uint256 amountIn = 100e18;

        vm.prank(user);
        tokenA.approve(address(executor), amountIn);

        address[] memory tokens = new address[](3);
        tokens[0] = address(tokenA);
        tokens[1] = address(tokenB);
        tokens[2] = address(tokenA);

        address[] memory routers = new address[](2);
        routers[0] = address(router1);
        routers[1] = address(router2);

        // Should fail with "No profit" error
        vm.prank(owner);
        executor.executeArbitrage(tokens, routers, amountIn, amountIn);
    }
}
